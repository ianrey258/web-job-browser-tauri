//! JobStreet PH (SEEK).
//!
//! Unlike onlinejobs.ph this is a client-rendered React app behind
//! Cloudflare: a plain HTTP fetch returns 403, so both the selectors below
//! and the test fixture come from a capture of the real, signed-in browser.
//!
//! The upside is that SEEK ships `data-automation` attributes as test hooks,
//! which are far more stable than its generated CSS class names.

use crate::error::{AppError, Result};
use crate::sites::selectors::{resolve, Overrides};
use crate::sites::{tidy, JobCard, SearchFilter, SiteAdapter};
use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;

pub const SITE_ID: &str = "jobstreet";
const ORIGIN: &str = "https://ph.jobstreet.com";

pub const SELECTORS_JSON: &str = include_str!("jobstreet.selectors.json");

#[derive(Debug, Deserialize)]
struct Selectors {
    card: String,
    title: String,
    company: String,
    location: String,
    listed: String,
    salary: String,
    snippet: String,
    applied: String,
    classification: String,
}

#[derive(Debug, Default)]
pub struct JobStreet {
    /// Selector repairs stored for this site, layered over the bundle.
    overrides: Overrides,
}

impl JobStreet {
    pub fn with_overrides(overrides: Overrides) -> Self {
        Self { overrides }
    }
}

impl SiteAdapter for JobStreet {
    fn id(&self) -> &'static str {
        SITE_ID
    }

    fn name(&self) -> &'static str {
        "JobStreet PH"
    }

    fn login_url(&self) -> &'static str {
        "https://ph.jobstreet.com/oauth/login"
    }

    fn home_url(&self) -> &'static str {
        "https://ph.jobstreet.com/jobs"
    }

    fn logged_in_probe(&self) -> &'static str {
        r#"!!document.querySelector('[data-automation="profile-menu"], a[href*="/profile"]')"#
    }

    fn selector_hints(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("card", "the repeating wrapper around one job in the results list"),
            ("title", "the job title link inside a card"),
            ("company", "the employer name inside a card"),
            ("location", "the location inside a card"),
            ("listed", "the element showing how long ago the job was posted"),
            ("salary", "the pay text inside a card, when present"),
            ("snippet", "the teaser text inside a card"),
            ("applied", "a marker the site puts on a card you have already applied to"),
            ("classification", "each category or sub-category label inside a card"),
        ]
    }

    fn ready_selector(&self) -> Option<&'static str> {
        Some(r#"article[data-automation="normalJob"]"#)
    }

    fn flags_applied_cards(&self) -> bool {
        true
    }

    /// SEEK has no usable work-type URL parameter we can verify — the search
    /// form's radio inputs carry React-generated runtime names — so job type
    /// is filtered from the parsed cards instead.
    fn filters_job_type_server_side(&self) -> bool {
        false
    }

    fn search_url(&self, filter: &SearchFilter, page: u32) -> String {
        // `/jobs` is the search form's own action; the `/<slug>-jobs` SEO
        // paths only exist for terms SEEK has pages for.
        let mut params = Vec::new();
        let keywords = filter.keywords.trim();
        if !keywords.is_empty() {
            params.push(format!("keywords={}", urlencode(keywords)));
        }
        if page > 1 {
            params.push(format!("page={page}"));
        }

        if params.is_empty() {
            format!("{ORIGIN}/jobs")
        } else {
            format!("{ORIGIN}/jobs?{}", params.join("&"))
        }
    }

    fn parse_cards(&self, html: &str) -> Result<Vec<JobCard>> {
        let sel: Selectors = resolve(SELECTORS_JSON, &self.overrides)?;

        let doc = Html::parse_document(html);
        let card_sel = compile(&sel.card)?;
        let title_sel = compile(&sel.title)?;
        let company_sel = compile(&sel.company)?;
        let location_sel = compile(&sel.location)?;
        let listed_sel = compile(&sel.listed)?;
        let salary_sel = compile(&sel.salary)?;
        let snippet_sel = compile(&sel.snippet)?;
        let applied_sel = compile(&sel.applied)?;
        let class_sel = compile(&sel.classification)?;
        let p_sel = compile("p")?;

        let mut out = Vec::new();
        for card in doc.select(&card_sel) {
            // The id is an attribute on the card itself, so there is nothing
            // to scrape out of a URL here.
            let Some(external_id) = card.value().attr("data-job-id").map(str::to_string) else {
                continue;
            };

            let Some(title_el) = card.select(&title_sel).next() else {
                continue;
            };
            let title = text_of(title_el);
            if title.is_empty() {
                continue;
            }

            // Drop SEEK's tracking query and fragment: they change per
            // render, and keeping them would defeat dedupe on the URL.
            let url = title_el
                .value()
                .attr("href")
                .map(|h| format!("{ORIGIN}{}", h.split(['?', '#']).next().unwrap_or(h)))
                .unwrap_or_else(|| format!("{ORIGIN}/job/{external_id}"));

            let mut tags: Vec<String> = card.select(&class_sel).map(text_of).collect();
            if let Some(loc) = card.select(&location_sel).next().map(text_of) {
                if !loc.is_empty() {
                    tags.insert(0, loc);
                }
            }
            tags.retain(|t| !t.is_empty());
            tags.dedup();

            out.push(JobCard {
                site: SITE_ID.to_string(),
                external_id,
                title,
                url,
                employer: card.select(&company_sel).next().map(text_of).filter(|s| !s.is_empty()),
                posted_at: card
                    .select(&listed_sel)
                    .next()
                    .map(text_of)
                    .and_then(|t| relative_to_utc(&t)),
                salary_text: card
                    .select(&salary_sel)
                    .next()
                    .map(text_of)
                    .filter(|s| !s.is_empty()),
                job_type: card.select(&p_sel).find_map(|p| job_type_from(&text_of(p))),
                snippet: card
                    .select(&snippet_sel)
                    .next()
                    .map(text_of)
                    .filter(|s| !s.is_empty()),
                tags,
                // SEEK renders this icon on a card you have applied to. It
                // is only ever read as a positive: a missing icon means
                // "nothing said", not "not applied".
                applied: card.select(&applied_sel).next().is_some(),
            });
        }
        Ok(out)
    }
}

fn compile(css: &str) -> Result<Selector> {
    Selector::parse(css).map_err(|e| AppError::Other(format!("bad selector {css:?}: {e}")))
}

fn text_of(el: ElementRef) -> String {
    tidy(&el.text().collect::<String>())
}

/// `"This is a Full time job"` -> `"full-time"`.
fn job_type_from(paragraph: &str) -> Option<String> {
    let rest = paragraph.strip_prefix("This is a ")?.strip_suffix(" job")?;
    Some(match rest {
        "Full time" => "full-time".to_string(),
        "Part time" => "part-time".to_string(),
        "Contract/Temp" => "contract".to_string(),
        "Casual/Vacation" => "casual".to_string(),
        other => other.to_ascii_lowercase().replace(' ', "-"),
    })
}

/// SEEK shows age, not a date: `33m ago`, `19h ago`, `18d ago`, `30d+ ago`.
///
/// The result is therefore derived, not reported — accurate to the unit
/// shown. `30d+` means "at least 30 days", so it is reported as 31 days old:
/// old enough to fall outside any recency window, without pretending to know
/// the real date.
fn relative_to_utc(label: &str) -> Option<String> {
    let token = label.split_whitespace().next()?;
    let token = token.strip_suffix("ago").unwrap_or(token);
    let capped = token.ends_with('+');
    let token = token.trim_end_matches('+');

    let unit = token.chars().last()?;
    let value: i64 = token[..token.len() - unit.len_utf8()].parse().ok()?;
    let value = if capped { value + 1 } else { value };

    let delta = match unit {
        'm' => chrono::Duration::minutes(value),
        'h' => chrono::Duration::hours(value),
        'd' => chrono::Duration::days(value),
        _ => return None,
    };
    Some((chrono::Utc::now() - delta).to_rfc3339())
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

    /// The job-card region of a signed-in capture taken 2026-12-22, with the
    /// page chrome (and therefore the account details) stripped out.
    const FIXTURE: &str = include_str!("../../tests/fixtures/jobstreet_search.html");

    fn cards() -> Vec<JobCard> {
        JobStreet::default().parse_cards(FIXTURE).expect("parse")
    }

    /// A second signed-in capture (2026-12-22, "Web Developer" page 2) in
    /// which exactly one card carries SEEK's already-applied marker.
    const APPLIED_FIXTURE: &str = include_str!("../../tests/fixtures/jobstreet_applied.html");

    #[test]
    fn recognises_the_card_the_board_marked_as_applied() {
        let cards = JobStreet::default().parse_cards(APPLIED_FIXTURE).expect("parse");
        let applied: Vec<_> = cards.iter().filter(|c| c.applied).collect();

        assert_eq!(applied.len(), 1, "fixture has exactly one applied card");
        assert_eq!(applied[0].external_id, "96589528");
        assert_eq!(applied[0].title, "Frontend Developer");
    }

    #[test]
    fn the_other_cards_are_not_flagged() {
        // The marker must be read per card. A selector that searched the
        // whole document would flag all thirty.
        let cards = JobStreet::default().parse_cards(APPLIED_FIXTURE).expect("parse");
        assert_eq!(cards.len(), 30);
        assert_eq!(cards.iter().filter(|c| !c.applied).count(), 29);
    }

    #[test]
    fn a_page_with_no_applications_flags_nothing() {
        assert!(cards().iter().all(|c| !c.applied));
    }

    #[test]
    fn parses_every_card_on_the_page() {
        assert_eq!(cards().len(), 30);
    }

    #[test]
    fn extracts_the_first_card_in_full() {
        let c = &cards()[0];
        assert_eq!(c.external_id, "96603808");
        assert_eq!(c.title, "Front-End Developer");
        assert_eq!(c.url, "https://ph.jobstreet.com/job/96603808");
        assert_eq!(
            c.employer.as_deref(),
            Some("MONOCRETE CONSTRUCTION PHILIPPINES, INC.")
        );
        assert_eq!(c.job_type.as_deref(), Some("full-time"));
        assert!(c.tags.iter().any(|t| t.contains("Metro Manila")));
        assert!(c.snippet.as_deref().unwrap().starts_with("Proficient understanding"));
    }

    #[test]
    fn tracking_query_is_stripped_so_urls_dedupe() {
        let cards = cards();
        assert!(!cards.is_empty());
        for c in cards {
            assert!(!c.url.contains('?'), "{}", c.url);
            assert!(!c.url.contains('#'), "{}", c.url);
            assert!(c.url.starts_with("https://ph.jobstreet.com/job/"));
        }
    }

    #[test]
    fn every_card_has_an_id_and_a_title() {
        let cards = cards();
        assert!(!cards.is_empty());
        for c in cards {
            assert!(!c.external_id.is_empty());
            assert!(!c.title.is_empty());
        }
    }

    #[test]
    fn ids_are_unique_so_dedupe_is_meaningful() {
        let cards = cards();
        assert!(!cards.is_empty());
        let mut ids: Vec<_> = cards.iter().map(|c| c.external_id.as_str()).collect();
        ids.sort_unstable();
        let total = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }

    #[test]
    fn employer_is_captured_unlike_onlinejobs() {
        // SEEK shows the company on the card; this is the field onlinejobs.ph
        // leaves empty, so a regression here is easy to miss.
        assert!(cards().iter().filter(|c| c.employer.is_some()).count() >= 25);
    }

    #[test]
    fn only_some_cards_carry_a_salary() {
        let with = cards().into_iter().filter(|c| c.salary_text.is_some()).count();
        assert!(with > 0, "fixture should include salaries");
        assert!(with < 30, "fixture should include cards without one");
    }

    #[test]
    fn relative_ages_become_timestamps_in_the_past() {
        let now = chrono::Utc::now();
        for c in cards() {
            let posted = c.posted_at.expect("every SEEK card shows an age");
            let parsed = chrono::DateTime::parse_from_rfc3339(&posted).expect("rfc3339");
            assert!(parsed <= now, "{posted} is in the future");
        }
    }

    #[test]
    fn parses_each_age_unit() {
        let minute = relative_to_utc("33m ago").unwrap();
        let day = relative_to_utc("18d ago").unwrap();
        let m = chrono::DateTime::parse_from_rfc3339(&minute).unwrap();
        let d = chrono::DateTime::parse_from_rfc3339(&day).unwrap();
        assert!(m > d, "33 minutes ago must be newer than 18 days ago");

        let age_h = (chrono::Utc::now() - m.with_timezone(&chrono::Utc)).num_minutes();
        assert!((32..=35).contains(&age_h), "got {age_h} minutes");
    }

    #[test]
    fn capped_age_is_reported_as_older_than_the_cap() {
        let capped = relative_to_utc("30d+ ago").unwrap();
        let parsed = chrono::DateTime::parse_from_rfc3339(&capped).unwrap();
        let days = (chrono::Utc::now() - parsed.with_timezone(&chrono::Utc)).num_days();
        assert_eq!(days, 31, "30d+ must fall outside a 30-day window");
    }

    #[test]
    fn an_unreadable_age_is_dropped_not_guessed() {
        assert_eq!(relative_to_utc("just now"), None);
        assert_eq!(relative_to_utc(""), None);
        assert_eq!(relative_to_utc("5y ago"), None);
    }

    #[test]
    fn job_type_phrasings_normalise() {
        assert_eq!(job_type_from("This is a Full time job").as_deref(), Some("full-time"));
        assert_eq!(job_type_from("This is a Part time job").as_deref(), Some("part-time"));
        assert_eq!(job_type_from("This is a Contract/Temp job").as_deref(), Some("contract"));
        assert_eq!(job_type_from("Proficient in React"), None);
    }

    #[test]
    fn search_url_uses_the_forms_own_action() {
        let f = SearchFilter { keywords: "react developer".into(), ..Default::default() };
        assert_eq!(
            JobStreet::default().search_url(&f, 1),
            "https://ph.jobstreet.com/jobs?keywords=react+developer"
        );
        assert_eq!(
            JobStreet::default().search_url(&f, 3),
            "https://ph.jobstreet.com/jobs?keywords=react+developer&page=3"
        );
    }

    #[test]
    fn an_empty_filter_still_produces_a_valid_url() {
        assert_eq!(
            JobStreet::default().search_url(&SearchFilter::default(), 1),
            "https://ph.jobstreet.com/jobs"
        );
    }

    #[test]
    fn job_type_checkboxes_never_reach_the_url() {
        // SEEK's work-type inputs have React-generated runtime names, so the
        // filter is applied to parsed cards instead. If this ever starts
        // emitting a parameter, the client-side filter must come out too.
        let f = SearchFilter {
            keywords: "dev".into(),
            full_time: true,
            part_time: true,
            gig: true,
            ..Default::default()
        };
        let url = JobStreet::default().search_url(&f, 1);
        assert!(!url.contains("worktype"), "{url}");
        assert!(!url.contains("Time"), "{url}");
    }

    #[test]
    fn unrelated_html_yields_no_cards_rather_than_erroring() {
        assert!(JobStreet::default().parse_cards("<html><body><p>hi</p></body></html>").unwrap().is_empty());
    }
}
