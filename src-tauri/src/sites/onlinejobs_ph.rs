//! onlinejobs.ph.
//!
//! Selectors live in `onlinejobs_ph.selectors.json` beside this file so the
//! Phase 5 repair path can replace them without touching Rust. They are
//! embedded at build time, so the shipped app needs no sidecar file.

use crate::error::{AppError, Result};
use crate::sites::selectors::{resolve, Overrides};
use crate::sites::{tidy, JobCard, JobDetail, SearchFilter, SiteAdapter};
use scraper::{ElementRef, Html, Node, Selector};
use serde::Deserialize;

pub const SITE_ID: &str = "onlinejobs_ph";
const ORIGIN: &str = "https://www.onlinejobs.ph";
/// The listing is paginated by result offset, not page number.
const PAGE_SIZE: u32 = 30;

pub const SELECTORS_JSON: &str = include_str!("onlinejobs_ph.selectors.json");

#[derive(Debug, Deserialize)]
struct Selectors {
    card: String,
    title: String,
    type_badge: String,
    posted: String,
    salary: String,
    snippet: String,
    tag: String,
    detail_description: String,
    detail_skill: String,
}

#[derive(Debug, Default)]
pub struct OnlineJobsPh {
    /// Selector repairs stored for this site, layered over the bundle.
    overrides: Overrides,
}

impl OnlineJobsPh {
    pub fn with_overrides(overrides: Overrides) -> Self {
        Self { overrides }
    }
}

impl SiteAdapter for OnlineJobsPh {
    fn id(&self) -> &'static str {
        SITE_ID
    }

    fn name(&self) -> &'static str {
        "OnlineJobs.ph"
    }

    fn login_url(&self) -> &'static str {
        "https://www.onlinejobs.ph/jobseekers/login"
    }

    fn home_url(&self) -> &'static str {
        "https://www.onlinejobs.ph/jobseekers/jobsearch"
    }

    fn logged_in_probe(&self) -> &'static str {
        // The logout link only renders for a signed-in jobseeker.
        r#"!!document.querySelector('a[href*="/jobseekers/logout"]')"#
    }

    fn search_url(&self, filter: &SearchFilter, page: u32) -> String {
        let mut params: Vec<String> = Vec::new();
        let keywords = filter.keywords.trim();
        if !keywords.is_empty() {
            params.push(format!("jobkeyword={}", urlencode(keywords)));
        }
        // The form posts these only when ticked; sending 0 narrows nothing
        // but does change the URL, which would fragment the dedupe cache.
        if filter.full_time {
            params.push("fullTime=1".into());
        }
        if filter.part_time {
            params.push("partTime=1".into());
        }
        if filter.gig {
            params.push("gig=1".into());
        }

        // Page 1 has no offset segment; later pages use (page-1)*30.
        let offset = page.saturating_sub(1) * PAGE_SIZE;
        let path = if offset == 0 {
            "/jobseekers/jobsearch".to_string()
        } else {
            format!("/jobseekers/jobsearch/{offset}")
        };

        if params.is_empty() {
            format!("{ORIGIN}{path}")
        } else {
            format!("{ORIGIN}{path}?{}", params.join("&"))
        }
    }

    fn selector_hints(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("card", "the repeating wrapper around one job in the results list"),
            ("title", "the job title inside a card"),
            ("type_badge", "the small full-time/part-time badge inside the title, which must be excluded from the title text"),
            ("posted", "the element carrying the machine-readable posting timestamp"),
            ("salary", "the pay text inside a card, as the site writes it"),
            ("snippet", "the teaser paragraph inside a card"),
            ("tag", "each skill tag link inside a card"),
            ("detail_description", "the full posting body on a single job's own page"),
            ("detail_skill", "each listed skill on a single job's own page"),
        ]
    }

    fn ready_selector(&self) -> Option<&'static str> {
        Some("div.jobpost-cat-box")
    }

    fn detail_ready_selector(&self) -> Option<&'static str> {
        Some("p#job-description")
    }

    fn parse_detail(&self, html: &str) -> Result<Option<JobDetail>> {
        let sel: Selectors = resolve(SELECTORS_JSON, &self.overrides)?;
        let doc = Html::parse_document(html);

        let Some(body) = doc.select(&compile(&sel.detail_description)?).next() else {
            return Ok(None);
        };

        Ok(Some(JobDetail {
            description: block_text(body),
            skills: doc
                .select(&compile(&sel.detail_skill)?)
                .map(|e| tidy(&e.text().collect::<String>()))
                .filter(|s| !s.is_empty())
                .collect(),
        }))
    }

    fn parse_cards(&self, html: &str) -> Result<Vec<JobCard>> {
        let sel: Selectors = resolve(SELECTORS_JSON, &self.overrides)?;

        let doc = Html::parse_document(html);
        let card_sel = compile(&sel.card)?;
        let title_sel = compile(&sel.title)?;
        let badge_sel = compile(&sel.type_badge)?;
        let posted_sel = compile(&sel.posted)?;
        let salary_sel = compile(&sel.salary)?;
        let snippet_sel = compile(&sel.snippet)?;
        let tag_sel = compile(&sel.tag)?;
        let inner_link_sel = compile(r#"a[href*="/jobseekers/job/"]"#)?;

        let mut out = Vec::new();
        for card in doc.select(&card_sel) {
            let Some(href) = card_href(card, &inner_link_sel) else {
                continue;
            };
            let Some(external_id) = job_id_from_href(&href) else {
                continue;
            };

            let title_el = card.select(&title_sel).next();
            let title = title_el.map(direct_text).unwrap_or_default();
            if title.is_empty() {
                continue;
            }

            // The badge's class carries a stable slug ("full-time"); its text
            // is display copy ("Full Time") and is likelier to be reworded.
            let job_type =
                card.select(&badge_sel).next().and_then(|b| b.value().attr("class")).and_then(
                    |c| {
                        c.split_whitespace()
                            .find(|c| matches!(*c, "full-time" | "part-time" | "gig" | "any"))
                            .map(str::to_string)
                    },
                );

            let posted_at = card
                .select(&posted_sel)
                .next()
                // data-temp-2 is UTC; data-temp is the same instant in PH
                // local time (+08:00).
                .and_then(|p| p.value().attr("data-temp-2"))
                .and_then(parse_utc_stamp);

            let salary_text = card
                .select(&salary_sel)
                .next()
                .map(|e| tidy(&e.text().collect::<String>()))
                .filter(|s| !s.is_empty() && s != "N/A");

            let snippet = card
                .select(&snippet_sel)
                .next()
                .map(|e| tidy(&e.text().collect::<String>()))
                .map(|s| s.trim_end_matches("See More").trim().to_string())
                .filter(|s| !s.is_empty());

            let tags: Vec<String> = card
                .select(&tag_sel)
                .map(|t| tidy(&t.text().collect::<String>()))
                .filter(|t| !t.is_empty())
                .collect();

            out.push(JobCard {
                site: SITE_ID.to_string(),
                external_id,
                title,
                url: format!("{ORIGIN}{href}"),
                // Not shown in the listing on this site.
                employer: None,
                posted_at,
                salary_text,
                job_type,
                snippet,
                tags,
                // onlinejobs.ph shows no applied marker on a search card.
                applied: false,
            });
        }
        Ok(out)
    }
}

/// Recover the job URL for a card.
///
/// In the source HTML an `<a>` wraps each card, but the card also contains
/// nested `<a>` tags ("See More", skill badges). Per the HTML5 adoption
/// agency algorithm, any conformant parser — html5ever here, and the browser
/// itself — closes the outer anchor early, which leaves the card as a
/// *sibling* of its own link rather than a child. So look backwards first,
/// and fall back to the in-card "See More" link, which points at the same
/// job and survives a future markup change in the other direction.
fn card_href(card: ElementRef, inner_link: &Selector) -> Option<String> {
    let from_sibling = card
        .prev_siblings()
        .filter_map(ElementRef::wrap)
        .find(|e| e.value().name() == "a")
        .and_then(|a| a.value().attr("href"))
        .filter(|h| h.contains("/jobseekers/job/"));

    from_sibling
        .or_else(|| card.select(inner_link).next().and_then(|a| a.value().attr("href")))
        .map(str::to_string)
}

fn compile(css: &str) -> Result<Selector> {
    Selector::parse(css).map_err(|e| AppError::Other(format!("bad selector {css:?}: {e}")))
}

/// Text of an element's own text nodes, skipping child elements. The title
/// `<h4>` contains a job-type `<span>`, which a plain `.text()` would glue
/// onto the end of the title.
fn direct_text(el: ElementRef) -> String {
    let raw: String = el
        .children()
        .filter_map(|n| match n.value() {
            Node::Text(t) => Some(t.to_string()),
            _ => None,
        })
        .collect();
    tidy(&raw)
}

/// `/jobseekers/job/some-slug-1782777` -> `1782777`.
fn job_id_from_href(href: &str) -> Option<String> {
    let id: String = href.rsplit('-').next()?.chars().take_while(char::is_ascii_digit).collect();
    (!id.is_empty()).then_some(id)
}

/// `2026-12-22 01:39:40` (UTC, no zone marker) -> RFC 3339.
fn parse_utc_stamp(raw: &str) -> Option<String> {
    let naive = chrono::NaiveDateTime::parse_from_str(raw.trim(), "%Y-%m-%d %H:%M:%S").ok()?;
    Some(naive.and_utc().to_rfc3339())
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

/// Text of an element with its `<br>` line breaks kept.
///
/// The posting is a single `<p>` whose structure lives entirely in `<br>`
/// tags; `.text()` alone would run every bullet into one line and lose the
/// shape a reader — and the model — relies on.
fn block_text(el: ElementRef) -> String {
    let mut out = String::new();
    for node in el.descendants() {
        match node.value() {
            scraper::Node::Text(t) => out.push_str(&t.text),
            scraper::Node::Element(e) if e.name() == "br" => out.push('\n'),
            _ => {}
        }
    }

    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from the live site on 2026-12-22. Re-fetch it when the
    /// selectors stop matching; a failure here is the early warning that the
    /// site's markup changed.
    const FIXTURE: &str = include_str!("../../tests/fixtures/onlinejobs_search.html");

    fn cards() -> Vec<JobCard> {
        OnlineJobsPh::default().parse_cards(FIXTURE).expect("parse")
    }

    /// A real job page fetched 2026-12-22 from
    /// `onlinejobs.ph/jobseekers/job/...-1114836`, CSRF token redacted.
    const DETAIL: &str = include_str!("../../tests/fixtures/onlinejobs_detail.html");

    #[test]
    fn reads_the_full_posting_from_the_job_page() {
        let d = OnlineJobsPh::default().parse_detail(DETAIL).expect("parse").expect("a posting");
        assert!(
            d.description.contains("Making outbound calls to prospects"),
            "{:?}",
            d.description
        );
        assert!(d.description.contains("Experience with sales and CRM"), "{:?}", d.description);
    }

    #[test]
    fn br_tags_become_line_breaks_not_run_on_text() {
        // The posting's whole structure is <br> tags. Collapsing them would
        // hand the model one unreadable paragraph.
        let d = OnlineJobsPh::default().parse_detail(DETAIL).unwrap().unwrap();
        let lines: Vec<_> = d.description.lines().collect();
        assert_eq!(lines.len(), 3, "{:?}", d.description);
        assert!(lines[0].starts_with("- Making outbound calls"), "{lines:?}");
        assert!(lines[2].starts_with("-Experience with sales"), "{lines:?}");
    }

    #[test]
    fn reads_the_listed_skills() {
        let d = OnlineJobsPh::default().parse_detail(DETAIL).unwrap().unwrap();
        assert_eq!(d.skills, vec!["Customer Service", "Sales", "Outbound Calls"]);
    }

    #[test]
    fn a_page_without_a_posting_is_none_not_an_empty_description() {
        // None means "could not read it"; an empty string would claim the
        // posting itself says nothing, and the caller must tell them apart.
        assert_eq!(
            OnlineJobsPh::default().parse_detail("<html><body>nope</body></html>").unwrap(),
            None
        );
    }

    #[test]
    fn the_search_page_is_not_mistaken_for_a_detail_page() {
        assert_eq!(OnlineJobsPh::default().parse_detail(FIXTURE).unwrap(), None);
    }

    #[test]
    fn parses_every_card_on_the_page() {
        assert_eq!(cards().len(), 30);
    }

    #[test]
    fn extracts_the_first_card_in_full() {
        let c = &cards()[0];
        assert_eq!(c.external_id, "1782777");
        assert_eq!(c.title, "Junior Web Developer & AI App Development Assistant");
        assert_eq!(
            c.url,
            "https://www.onlinejobs.ph/jobseekers/job/junior-web-developer-ai-app-development-assistant-1782777"
        );
        assert_eq!(c.posted_at.as_deref(), Some("2026-12-22T01:39:40+00:00"));
        assert_eq!(c.salary_text.as_deref(), Some("5/hr"));
        assert_eq!(c.job_type.as_deref(), Some("any"));
        assert_eq!(c.tags, ["Javascript", "Fullstack", "Software QA Testing"]);
        assert!(c.snippet.as_deref().unwrap().starts_with("Rate: $5 USD per hour"));
    }

    #[test]
    fn title_excludes_the_job_type_badge() {
        // `<h4>Title <span class="badge">Any</span></h4>` must not yield
        // "Title Any".
        let cards = cards();
        assert!(!cards.is_empty(), "guard against passing on an empty parse");
        for c in cards {
            assert!(!c.title.ends_with("Any"), "badge leaked into {:?}", c.title);
            assert!(!c.title.ends_with("Full Time"), "badge leaked into {:?}", c.title);
        }
    }

    #[test]
    fn every_card_has_an_id_and_an_absolute_url() {
        let cards = cards();
        assert!(!cards.is_empty(), "guard against passing on an empty parse");
        for c in cards {
            assert!(!c.external_id.is_empty());
            assert!(c.url.starts_with("https://www.onlinejobs.ph/jobseekers/job/"));
        }
    }

    #[test]
    fn ids_are_unique_so_dedupe_is_meaningful() {
        let cards = cards();
        assert!(!cards.is_empty(), "guard against passing on an empty parse");
        let mut ids: Vec<_> = cards.iter().map(|c| c.external_id.as_str()).collect();
        ids.sort_unstable();
        let total = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }

    #[test]
    fn na_and_blank_salaries_become_none() {
        // The fixture contains both "" and "N/A" rows; neither should reach
        // the UI as a value.
        let salaries: Vec<_> = cards().into_iter().filter_map(|c| c.salary_text).collect();
        assert!(!salaries.is_empty(), "guard against passing on an empty parse");
        assert!(salaries.iter().all(|s| !s.is_empty() && s != "N/A"));
        assert!(salaries.len() < 30, "fixture should include empty salaries");
    }

    #[test]
    fn page_one_has_no_offset_segment() {
        let f = SearchFilter { keywords: "developer".into(), ..Default::default() };
        assert_eq!(
            OnlineJobsPh::default().search_url(&f, 1),
            "https://www.onlinejobs.ph/jobseekers/jobsearch?jobkeyword=developer"
        );
    }

    #[test]
    fn later_pages_use_a_result_offset() {
        let f = SearchFilter { keywords: "developer".into(), ..Default::default() };
        assert_eq!(
            OnlineJobsPh::default().search_url(&f, 3),
            "https://www.onlinejobs.ph/jobseekers/jobsearch/60?jobkeyword=developer"
        );
    }

    #[test]
    fn only_ticked_job_types_reach_the_url() {
        let f = SearchFilter {
            keywords: "react dev".into(),
            full_time: true,
            gig: true,
            ..Default::default()
        };
        let url = OnlineJobsPh::default().search_url(&f, 1);
        assert!(url.contains("jobkeyword=react+dev"), "{url}");
        assert!(url.contains("fullTime=1"), "{url}");
        assert!(url.contains("gig=1"), "{url}");
        assert!(!url.contains("partTime"), "{url}");
    }

    #[test]
    fn an_empty_filter_still_produces_a_valid_url() {
        assert_eq!(
            OnlineJobsPh::default().search_url(&SearchFilter::default(), 1),
            "https://www.onlinejobs.ph/jobseekers/jobsearch"
        );
    }

    #[test]
    fn job_id_comes_from_the_slug_tail() {
        assert_eq!(job_id_from_href("/jobseekers/job/a-b-c-123").as_deref(), Some("123"));
        assert_eq!(job_id_from_href("/jobseekers/job/noid").as_deref(), None);
        assert_eq!(job_id_from_href("").as_deref(), None);
    }

    #[test]
    fn a_malformed_timestamp_is_dropped_not_guessed() {
        assert_eq!(
            parse_utc_stamp("2026-12-22 01:39:40").as_deref(),
            Some("2026-12-22T01:39:40+00:00")
        );
        assert_eq!(parse_utc_stamp("yesterday"), None);
        assert_eq!(parse_utc_stamp(""), None);
    }

    #[test]
    fn unrelated_html_yields_no_cards_rather_than_erroring() {
        assert!(OnlineJobsPh::default()
            .parse_cards("<html><body><p>hi</p></body></html>")
            .unwrap()
            .is_empty());
    }
}
