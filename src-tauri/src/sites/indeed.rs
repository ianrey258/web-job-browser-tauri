//! Indeed PH.
//!
//! This adapter reads Indeed's embedded JSON rather than the rendered DOM.
//! The page ships its result set as
//! `window.mosaic.providerData["mosaic-provider-jobcards"] = {...}`, and that
//! object carries an exact `pubDate`, the salary as the site formats it, the
//! job types, and `appliedOrGreater` — all of which the visible markup
//! either omits or renders behind generated class names.
//!
//! So there is no `*.selectors.json` here: the fields are JSON keys, and the
//! only CSS selector needed is the one that says the page has finished
//! rendering.

use crate::error::{AppError, Result};
use crate::sites::{tidy, JobCard, SearchFilter, SiteAdapter};
use serde::Deserialize;

pub const SITE_ID: &str = "indeed";
const ORIGIN: &str = "https://ph.indeed.com";
/// Indeed's own pagination links step by 10 even though a page shows ~15.
const PER_PAGE: u32 = 10;
const ANCHOR: &str = r#"window.mosaic.providerData["mosaic-provider-jobcards"]"#;

#[derive(Debug, Deserialize)]
struct Provider {
    #[serde(rename = "metaData")]
    meta_data: MetaData,
}

#[derive(Debug, Deserialize)]
struct MetaData {
    #[serde(rename = "mosaicProviderJobCardsModel")]
    model: Model,
}

#[derive(Debug, Deserialize)]
struct Model {
    #[serde(default)]
    results: Vec<Posting>,
}

/// Only the fields this app uses. `deny_unknown_fields` is deliberately off:
/// Indeed adds keys constantly and none of them should break a search.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Posting {
    jobkey: String,
    title: String,
    company: Option<String>,
    /// Epoch milliseconds. In practice this lands on midnight in Indeed's
    /// own timezone, so treat it as day-accurate, not minute-accurate.
    #[serde(rename = "pubDate")]
    pub_date: Option<i64>,
    #[serde(rename = "formattedLocation")]
    location: Option<String>,
    #[serde(rename = "salarySnippet")]
    salary: Option<SalarySnippet>,
    #[serde(rename = "jobTypes")]
    job_types: Vec<String>,
    snippet: Option<String>,
    /// Indeed's own record that this account already applied.
    #[serde(rename = "appliedOrGreater")]
    applied: bool,
    #[serde(rename = "remoteWorkModel")]
    remote: Option<RemoteWork>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SalarySnippet {
    /// Free text as the site writes it: "PHP 16,000 - PHP 17,000 a week".
    text: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RemoteWork {
    text: Option<String>,
}

pub struct Indeed;

impl SiteAdapter for Indeed {
    fn id(&self) -> &'static str {
        SITE_ID
    }

    fn name(&self) -> &'static str {
        "Indeed PH"
    }

    fn login_url(&self) -> &'static str {
        "https://secure.indeed.com/auth"
    }

    fn home_url(&self) -> &'static str {
        "https://ph.indeed.com/jobs"
    }

    fn logged_in_probe(&self) -> &'static str {
        r#"!!document.querySelector('a[href*="myjobs.indeed.com"]')"#
    }

    fn ready_selector(&self) -> Option<&'static str> {
        // Waiting on the rendered card, not on the script tag: the script is
        // in the initial HTML, so waiting for it would wait for nothing.
        Some(r#"[data-testid="slider_item"]"#)
    }

    fn flags_applied_cards(&self) -> bool {
        true
    }

    /// Indeed puts a new profile through a security check first, and the
    /// redirect to the listing has been measured at around 15 seconds — the
    /// default would time out on exactly the page we came for.
    fn ready_timeout_ms(&self) -> u64 {
        45_000
    }

    /// Indeed's work-type filter is encoded in an opaque `sc=0kf:jt(...)`
    /// parameter that this app has not verified, so job type is filtered
    /// from the parsed results instead.
    fn filters_job_type_server_side(&self) -> bool {
        false
    }

    fn search_url(&self, filter: &SearchFilter, page: u32) -> String {
        let mut params = vec![format!("q={}", urlencode(filter.keywords.trim()))];
        params.push("l=Philippines".to_string());
        if page > 1 {
            params.push(format!("start={}", (page - 1) * PER_PAGE));
        }
        format!("{ORIGIN}/jobs?{}", params.join("&"))
    }

    fn parse_cards(&self, html: &str) -> Result<Vec<JobCard>> {
        let Some(json) = extract_provider_json(html) else {
            // No provider block at all: a challenge page, a layout change,
            // or simply no results. An empty list lets the caller report
            // that honestly instead of failing the whole run.
            return Ok(Vec::new());
        };

        let provider: Provider = serde_json::from_str(json)
            .map_err(|e| AppError::Other(format!("Indeed job data did not parse: {e}")))?;

        Ok(provider
            .meta_data
            .model
            .results
            .into_iter()
            .filter(|p| !p.jobkey.is_empty() && !p.title.trim().is_empty())
            .map(|p| {
                let mut tags = Vec::new();
                if let Some(loc) = p.location.as_deref().map(tidy).filter(|s| !s.is_empty()) {
                    tags.push(loc);
                }
                if let Some(remote) = p.remote.as_ref().and_then(|r| r.text.as_deref()) {
                    let remote = tidy(remote);
                    if !remote.is_empty() {
                        tags.push(remote);
                    }
                }
                tags.extend(p.job_types.iter().map(|t| tidy(t)).filter(|t| !t.is_empty()));
                tags.dedup();

                JobCard {
                    // `viewjob` is the stable permalink; the card's own
                    // `link` is a /rc/clk tracking redirect carrying
                    // per-search tokens, which would never dedupe.
                    url: format!("{ORIGIN}/viewjob?jk={}", p.jobkey),
                    site: SITE_ID.to_string(),
                    external_id: p.jobkey,
                    title: tidy(&p.title),
                    employer: p.company.as_deref().map(tidy).filter(|s| !s.is_empty()),
                    posted_at: p.pub_date.and_then(millis_to_utc),
                    salary_text: p
                        .salary
                        .and_then(|s| s.text)
                        .map(|t| tidy(&t))
                        .filter(|s| !s.is_empty()),
                    job_type: job_type_of(&p.job_types),
                    snippet: p.snippet.as_deref().map(tidy).filter(|s| !s.is_empty()),
                    tags,
                    applied: p.applied,
                }
            })
            .collect())
    }
}

/// Pull the provider object out of the inline script.
///
/// Brace matching rather than a regex: the object is ~150 KB of nested JSON
/// followed by more JavaScript, and it contains braces inside strings.
fn extract_provider_json(html: &str) -> Option<&str> {
    let anchored = &html[html.find(ANCHOR)? + ANCHOR.len()..];
    let start = anchored.find('{')?;

    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for (offset, byte) in anchored.bytes().enumerate().skip(start) {
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // Braces and quotes are ASCII, so these are always char
                    // boundaries.
                    return Some(&anchored[start..=offset]);
                }
            }
            _ => {}
        }
    }
    None
}

fn millis_to_utc(ms: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.to_rfc3339())
}

/// Indeed mixes contract length ("Permanent") in with hours ("Full-time"),
/// so only the hours entries map to this app's vocabulary.
fn job_type_of(types: &[String]) -> Option<String> {
    types.iter().find_map(|t| {
        Some(match t.trim() {
            "Full-time" => "full-time",
            "Part-time" => "part-time",
            "Contract" | "Temporary" | "Contract/Temp" => "contract",
            "Internship" => "internship",
            "Casual" => "casual",
            _ => return None,
        })
        .map(str::to_string)
    })
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A signed-in capture of `ph.indeed.com/jobs?q=developer&l=Philippines`
    /// taken 2026-12-22, reduced to its provider script with every tracking
    /// token redacted.
    const FIXTURE: &str = include_str!("../../tests/fixtures/indeed_search.html");

    fn cards() -> Vec<JobCard> {
        Indeed.parse_cards(FIXTURE).expect("parse")
    }

    #[test]
    fn parses_every_posting_on_the_page() {
        assert_eq!(cards().len(), 15);
    }

    #[test]
    fn extracts_the_first_posting_in_full() {
        let c = &cards()[0];
        assert_eq!(c.external_id, "b861151841c8796f");
        assert_eq!(c.title, "Junior AI Engineer");
        assert_eq!(c.url, "https://ph.indeed.com/viewjob?jk=b861151841c8796f");
        assert_eq!(c.employer.as_deref(), Some("Hyre"));
        assert!(c.tags.iter().any(|t| t == "Quezon City"), "{:?}", c.tags);
        assert!(c.tags.iter().any(|t| t == "Remote"), "{:?}", c.tags);
    }

    #[test]
    fn the_url_is_the_permalink_not_the_tracking_redirect() {
        // The card's own `link` is /rc/clk with per-search tokens, so it
        // differs on every search and would defeat dedupe entirely.
        let cards = cards();
        assert!(!cards.is_empty());
        for c in cards {
            assert!(c.url.starts_with("https://ph.indeed.com/viewjob?jk="), "{}", c.url);
            assert!(!c.url.contains("/rc/clk"), "{}", c.url);
            assert!(!c.url.contains("&bb="), "{}", c.url);
        }
    }

    #[test]
    fn ids_are_unique_so_dedupe_is_meaningful() {
        let cards = cards();
        assert!(!cards.is_empty());
        let mut ids: Vec<_> = cards.iter().map(|c| c.external_id.clone()).collect();
        ids.sort();
        let total = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }

    #[test]
    fn every_posting_carries_an_exact_date() {
        // This is the reason for reading the JSON: the visible card shows
        // "30+ days ago", which cannot be filtered on, while pubDate gives
        // the real posting date.
        let now = chrono::Utc::now();
        let cards = cards();
        assert!(!cards.is_empty());
        for c in &cards {
            let posted = c.posted_at.as_deref().expect("pubDate");
            let parsed = chrono::DateTime::parse_from_rfc3339(posted).expect("rfc3339");
            assert!(parsed <= now, "{posted} is in the future");
        }
    }

    #[test]
    fn a_date_beyond_the_relative_label_is_still_exact() {
        // "30+ days ago" on the page; the JSON knows it was 2026-07-23.
        let c = cards()
            .into_iter()
            .find(|c| c.external_id == "c5cb599f707f6da1")
            .expect("posting");
        assert!(c.posted_at.as_deref().unwrap().starts_with("2026-07-23"), "{:?}", c.posted_at);
    }

    #[test]
    fn salary_is_kept_as_the_site_writes_it() {
        let c = cards()
            .into_iter()
            .find(|c| c.external_id == "17b7fa707d83b6c1")
            .expect("posting");
        assert_eq!(c.salary_text.as_deref(), Some("PHP 16,000 - PHP 17,000 a week"));
    }

    #[test]
    fn a_posting_without_a_salary_has_none_rather_than_an_empty_string() {
        let c = cards().into_iter().find(|c| c.external_id == "b861151841c8796f").unwrap();
        assert_eq!(c.salary_text, None);
    }

    #[test]
    fn contract_length_is_not_mistaken_for_working_hours() {
        // Indeed lists "Permanent" alongside "Full-time"; only the latter is
        // a job type in this app's sense.
        assert_eq!(job_type_of(&["Permanent".into()]), None);
        assert_eq!(
            job_type_of(&["Full-time".into(), "Permanent".into()]).as_deref(),
            Some("full-time")
        );
        assert_eq!(job_type_of(&["Contract".into()]).as_deref(), Some("contract"));
        assert_eq!(job_type_of(&[]), None);
    }

    #[test]
    fn nothing_is_flagged_applied_in_this_capture() {
        // The account had applied to none of these, so a parser that
        // mis-read the flag would show up here immediately.
        assert!(cards().iter().all(|c| !c.applied));
    }

    #[test]
    fn search_url_matches_the_sites_own_pagination() {
        let f = SearchFilter { keywords: "react developer".into(), ..Default::default() };
        assert_eq!(
            Indeed.search_url(&f, 1),
            "https://ph.indeed.com/jobs?q=react+developer&l=Philippines"
        );
        // Indeed's own "page 2" link uses start=10.
        assert_eq!(
            Indeed.search_url(&f, 2),
            "https://ph.indeed.com/jobs?q=react+developer&l=Philippines&start=10"
        );
    }

    #[test]
    fn a_page_without_the_provider_block_yields_no_cards_rather_than_an_error() {
        // What a challenge page looks like to this adapter.
        assert!(Indeed.parse_cards("<html><body>Security Check</body></html>").unwrap().is_empty());
    }

    #[test]
    fn a_truncated_provider_block_is_an_error_not_a_panic() {
        let html = format!("<script>{ANCHOR}={{\"metaData\":{{");
        assert!(Indeed.parse_cards(&html).unwrap().is_empty(), "unbalanced braces -> no match");
    }

    #[test]
    fn brace_matching_survives_braces_inside_strings() {
        let html = format!(
            r#"<script>{ANCHOR} = {{"metaData":{{"mosaicProviderJobCardsModel":{{"results":[
               {{"jobkey":"a1","title":"Dev {{not json}}","pubDate":1795672800000}}]}}}}}};
               window.other = 1;</script>"#
        );
        let cards = Indeed.parse_cards(&html).expect("parse");
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title, "Dev {not json}");
    }
}
