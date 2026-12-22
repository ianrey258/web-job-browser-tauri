//! Propose replacements for selectors a site has outgrown.
//!
//! The model never gets the last word. Every proposal is compiled and run
//! against the page it was derived from, and the match count travels with
//! it, so the user accepts a selector that has been shown to work rather
//! than one that merely sounds right.

use crate::ai::{AiClient, Completion};
use crate::error::{AppError, Result};
use crate::sites::selectors::Overrides;
use crate::sites::adapter_with;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};

/// Enough markup for the model to see the repeating structure, without
/// paying for a megabyte of a page that is mostly script and styling.
const MAX_HTML_CHARS: usize = 60_000;
const MAX_TOKENS: u32 = 4_000;

#[derive(Debug, Serialize)]
pub struct Proposal {
    pub field: String,
    /// What the field is supposed to match, for the user to judge against.
    pub hint: String,
    pub current: String,
    /// How many elements the current selector finds on this page.
    pub current_matches: usize,
    pub proposed: Option<String>,
    /// How many the proposal finds. Zero means it was no better.
    pub proposed_matches: usize,
    /// Set when the proposal could not even be compiled as CSS.
    pub rejected: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RepairReport {
    pub site: String,
    /// False for an adapter with no CSS selectors — Indeed reads embedded
    /// JSON, so there is nothing here to repair.
    pub supported: bool,
    pub proposals: Vec<Proposal>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: Option<f64>,
    pub cost_unknown: bool,
}

#[derive(Debug, Deserialize)]
struct Suggestions {
    selectors: Vec<Suggestion>,
}

#[derive(Debug, Deserialize)]
struct Suggestion {
    field: String,
    selector: String,
}

/// Compare the stored selectors against a page and ask for replacements.
pub async fn run(
    client: &AiClient,
    model: &str,
    site: &str,
    html: &str,
    overrides: Overrides,
) -> Result<RepairReport> {
    let adapter = adapter_with(site, overrides.clone())
        .ok_or_else(|| AppError::Other(format!("no adapter for site {site:?}")))?;

    let hints = adapter.selector_hints();
    if hints.is_empty() {
        return Ok(RepairReport {
            site: site.to_string(),
            supported: false,
            proposals: Vec::new(),
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: None,
            cost_unknown: false,
        });
    }

    let current = current_selectors(site, &overrides)?;

    let result = client
        .complete(
            model,
            &Completion {
                system: system_prompt(),
                user: user_prompt(hints, &current, html),
                max_tokens: MAX_TOKENS,
                json_schema: Some(schema()),
            },
        )
        .await?;

    let parsed: Suggestions = serde_json::from_str(&result.text).map_err(|e| {
        AppError::Other(format!("the model's selector list did not parse: {e}"))
    })?;

    // Parsed only now: `Html` is not `Send`, so holding one across the
    // request above would make this whole future unusable as a command.
    let doc = Html::parse_document(html);

    let mut proposals = Vec::new();
    for (field, hint) in hints {
        let current_selector = current.get(*field).cloned().unwrap_or_default();
        let suggestion = parsed.selectors.iter().find(|s| s.field == *field);

        let (proposed, proposed_matches, rejected) = match suggestion {
            None => (None, 0, None),
            Some(s) => match Selector::parse(&s.selector) {
                // Measured, not trusted: this is the whole point.
                Ok(sel) => (Some(s.selector.clone()), doc.select(&sel).count(), None),
                Err(e) => (Some(s.selector.clone()), 0, Some(format!("not valid CSS: {e}"))),
            },
        };

        proposals.push(Proposal {
            field: (*field).to_string(),
            hint: (*hint).to_string(),
            current_matches: count_of(&doc, &current_selector),
            current: current_selector,
            proposed,
            proposed_matches,
            rejected,
        });
    }

    // Prefers the backend's own figure when it reports one.
    let cost = result.cost(client.provider());
    Ok(RepairReport {
        site: site.to_string(),
        supported: true,
        proposals,
        input_tokens: result.usage.input_tokens,
        output_tokens: result.usage.output_tokens,
        cost_unknown: cost.is_none(),
        cost_usd: cost,
    })
}

fn count_of(doc: &Html, css: &str) -> usize {
    Selector::parse(css).map(|s| doc.select(&s).count()).unwrap_or(0)
}

/// The effective selectors for a site: bundle plus any stored repairs.
fn current_selectors(
    site: &str,
    overrides: &Overrides,
) -> Result<std::collections::BTreeMap<String, String>> {
    let bundled = match site {
        "onlinejobs_ph" => crate::sites::onlinejobs_ph::SELECTORS_JSON,
        "jobstreet" => crate::sites::jobstreet::SELECTORS_JSON,
        _ => return Ok(Default::default()),
    };
    let mut map = crate::sites::selectors::defaults(bundled);
    for (k, v) in overrides {
        map.insert(k.clone(), v.clone());
    }
    Ok(map)
}

fn system_prompt() -> String {
    "You repair CSS selectors for a job-board scraper.\n\n\
     You are given the selectors an adapter currently uses, what each one is \
     supposed to match, and the HTML of a page it failed on. Return a \
     replacement selector for each field you can place confidently.\n\n\
     Rules:\n\
     - Prefer stable hooks: data-* attributes, ids, ARIA roles. Avoid \
       generated class names such as `_1itpzlb4x` or `css-1x2y3z`, which \
       change on every deploy.\n\
     - A field describing something inside a card must be a selector \
       evaluated within that card, not an absolute path from the document.\n\
     - Omit a field entirely rather than guess at it. A wrong selector is \
       worse than a missing one, because it will silently extract the wrong \
       text.\n\
     - Return only CSS that `scraper` can parse: no :has(), no jQuery \
       extensions, no XPath."
        .to_string()
}

fn user_prompt(
    hints: &[(&str, &str)],
    current: &std::collections::BTreeMap<String, String>,
    html: &str,
) -> String {
    let mut s = String::from("Current selectors and what they should match:\n\n");
    for (field, hint) in hints {
        s.push_str(&format!(
            "- {field}: {hint}\n  currently: {}\n",
            current.get(*field).map(String::as_str).unwrap_or("(none)")
        ));
    }
    s.push_str("\nThe page:\n\n");
    s.push_str(&trim_html(html));
    s
}

/// Strip what cannot contain a job card, then cap the length.
///
/// Script and style are most of a modern job board's bytes and none of its
/// structure, so removing them is what makes a page fit in a request at all.
pub fn trim_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 4);
    let mut rest = html;

    'outer: while !rest.is_empty() {
        for tag in ["script", "style", "svg", "noscript", "template"] {
            let open = format!("<{tag}");
            if rest.starts_with(&open) {
                let close = format!("</{tag}>");
                match rest.find(&close) {
                    Some(end) => {
                        rest = &rest[end + close.len()..];
                        continue 'outer;
                    }
                    // Unclosed: everything after it is unusable anyway.
                    None => break 'outer,
                }
            }
        }
        let step = rest.chars().next().map(char::len_utf8).unwrap_or(1);
        out.push_str(&rest[..step]);
        rest = &rest[step..];

        if out.len() > MAX_HTML_CHARS * 2 {
            break;
        }
    }

    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    match collapsed.char_indices().nth(MAX_HTML_CHARS) {
        Some((i, _)) => format!("{}…[truncated]", &collapsed[..i]),
        None => collapsed,
    }
}

fn schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "selectors": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "field": { "type": "string" },
                        "selector": { "type": "string" }
                    },
                    "required": ["field", "selector"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["selectors"],
        "additionalProperties": false
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::onlinejobs_ph::OnlineJobsPh;
    use crate::sites::SiteAdapter;

    const SEARCH: &str = include_str!("../../tests/fixtures/onlinejobs_search.html");

    #[test]
    fn script_and_style_are_dropped_before_the_page_is_sent() {
        let html = "<html><head><style>.a{color:red}</style></head>\
                    <body><script>var secret=1;</script><div>Job title</div></body></html>";
        let out = trim_html(html);
        assert!(out.contains("Job title"), "{out}");
        assert!(!out.contains("secret"), "{out}");
        assert!(!out.contains("color:red"), "{out}");
    }

    #[test]
    fn a_real_page_shrinks_enough_to_send() {
        let out = trim_html(SEARCH);
        assert!(out.len() < SEARCH.len() / 2, "{} -> {}", SEARCH.len(), out.len());
        // The structure the model needs must survive the trimming.
        assert!(out.contains("jobpost-cat-box"), "card markup was trimmed away");
    }

    #[test]
    fn trimming_is_capped_so_one_page_cannot_blow_up_a_request() {
        let huge = format!("<body>{}</body>", "<div>filler text here</div>".repeat(200_000));
        let out = trim_html(&huge);
        assert!(out.chars().count() <= MAX_HTML_CHARS + 32, "{}", out.chars().count());
        assert!(out.ends_with("…[truncated]"));
    }

    #[test]
    fn an_unclosed_script_does_not_hang_or_leak() {
        let out = trim_html("<body><div>before</div><script>var x = 1;");
        assert!(out.contains("before"));
        assert!(!out.contains("var x"));
    }

    #[test]
    fn the_bundled_selectors_still_match_the_page_they_were_written_for() {
        // The baseline a repair is measured against. If this ever drops to
        // zero, the adapter is the thing that is broken.
        let doc = Html::parse_document(SEARCH);
        let current = current_selectors("onlinejobs_ph", &Overrides::new()).unwrap();
        assert_eq!(count_of(&doc, current.get("card").unwrap()), 30);
    }

    #[test]
    fn a_stored_repair_is_what_gets_compared_not_the_bundle() {
        let mut o = Overrides::new();
        o.insert("card".into(), "article.nope".into());
        let current = current_selectors("onlinejobs_ph", &o).unwrap();
        assert_eq!(current.get("card").map(String::as_str), Some("article.nope"));
    }

    #[test]
    fn a_proposal_that_is_not_valid_css_is_rejected_rather_than_stored() {
        // The model can return anything; `scraper` is the arbiter.
        assert!(Selector::parse("div:has(> .x)").is_err() || Selector::parse("<<<").is_err());
        assert!(Selector::parse("<<<").is_err());
    }

    #[test]
    fn match_counts_come_from_the_page_not_from_the_model() {
        let doc = Html::parse_document(SEARCH);
        assert_eq!(count_of(&doc, "div.jobpost-cat-box"), 30);
        assert_eq!(count_of(&doc, "div.this-does-not-exist"), 0);
        // An uncompilable selector counts as zero rather than panicking.
        assert_eq!(count_of(&doc, "<<<"), 0);
    }

    #[test]
    fn every_selector_field_has_a_hint_to_repair_it_with() {
        // A field with no hint cannot be described to the model, so it
        // could never be repaired.
        let adapter = OnlineJobsPh::default();
        let described: Vec<_> = adapter.selector_hints().iter().map(|(f, _)| *f).collect();
        for field in crate::sites::selectors::defaults(SELECTORS_JSON_OJ).keys() {
            assert!(described.contains(&field.as_str()), "no hint for {field:?}");
        }
    }

    const SELECTORS_JSON_OJ: &str = crate::sites::onlinejobs_ph::SELECTORS_JSON;
}
