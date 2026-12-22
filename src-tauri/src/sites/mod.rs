pub mod indeed;
pub mod jobstreet;
pub mod onlinejobs_ph;
pub mod selectors;

use crate::error::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SearchFilter {
    #[serde(default)]
    pub keywords: String,
    /// Applied in Rust, not by the site: onlinejobs.ph has no date parameter.
    pub posted_within_days: Option<u32>,
    #[serde(default)]
    pub full_time: bool,
    #[serde(default)]
    pub part_time: bool,
    #[serde(default)]
    pub gig: bool,
    #[serde(default = "default_max_pages")]
    pub max_pages: u32,
}

fn default_max_pages() -> u32 {
    2
}

impl Default for SearchFilter {
    fn default() -> Self {
        Self {
            keywords: String::new(),
            posted_within_days: None,
            full_time: false,
            part_time: false,
            gig: false,
            max_pages: default_max_pages(),
        }
    }
}

/// The parts of a job's own page that a search card cannot carry.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct JobDetail {
    /// The full posting text, with the page's line breaks preserved: a
    /// cover letter written from a one-line teaser reads like one.
    pub description: String,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobCard {
    pub site: String,
    pub external_id: String,
    pub title: String,
    pub url: String,
    /// None where the site does not show it in the listing — onlinejobs.ph
    /// does not, so this stays empty until the detail page is opened.
    pub employer: Option<String>,
    /// RFC 3339 UTC.
    pub posted_at: Option<String>,
    /// Raw text. Values range from "5/hr" to "Up to USD 2500 per mo" to
    /// "N/A"; parsing it into a number would invent precision.
    pub salary_text: Option<String>,
    pub job_type: Option<String>,
    pub snippet: Option<String>,
    pub tags: Vec<String>,
    /// The board marked this card as one you have already applied to.
    ///
    /// Only ever set to `true` by an adapter that found a positive marker.
    /// Its absence is not evidence you have not applied — a board that stops
    /// rendering the marker must not silently un-apply your history.
    pub applied: bool,
}

/// Everything site-specific lives behind this. `search_url` and `parse_cards`
/// are deliberately pure so they can be tested against saved HTML without a
/// browser; driving the browser is the pipeline's job.
pub trait SiteAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn login_url(&self) -> &'static str;
    fn home_url(&self) -> &'static str;
    /// A JavaScript expression evaluating to a boolean, run in the page.
    fn logged_in_probe(&self) -> &'static str;
    fn search_url(&self, filter: &SearchFilter, page: u32) -> String;
    /// A CSS selector that only exists once results have rendered. Needed on
    /// client-rendered sites, where the document load event fires first.
    fn ready_selector(&self) -> Option<&'static str> {
        None
    }

    /// True when this adapter can recognise an already-applied card. False
    /// means applied jobs simply go unflagged, which the UI must say rather
    /// than implying you have applied to none.
    fn flags_applied_cards(&self) -> bool {
        false
    }

    /// How long to wait for `ready_selector` before giving up, in ms.
    fn ready_timeout_ms(&self) -> u64 {
        15_000
    }

    /// True when the site's own search URL can narrow by job type. When
    /// false the pipeline filters the parsed cards instead.
    fn filters_job_type_server_side(&self) -> bool {
        true
    }
    fn parse_cards(&self, html: &str) -> Result<Vec<JobCard>>;

    /// Read a single job's own page. `None` means this adapter has no
    /// verified parser for it, so the caller must not treat an empty
    /// description as "the posting says nothing".
    fn parse_detail(&self, _html: &str) -> Result<Option<JobDetail>> {
        Ok(None)
    }

    /// What each selector in this adapter's bundle is supposed to match,
    /// in plain words. Used to ask for a repair, and to show the user what
    /// a proposed selector is meant to do.
    ///
    /// Empty for an adapter with no CSS selectors.
    fn selector_hints(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    /// A selector that only exists once the detail page has rendered.
    fn detail_ready_selector(&self) -> Option<&'static str> {
        None
    }
}

/// An adapter running on stored selector repairs.
///
/// Indeed takes none: it reads the page's embedded JSON, so it has no CSS
/// selectors that could need repairing.
pub fn adapter_with(
    site_id: &str,
    overrides: selectors::Overrides,
) -> Option<Box<dyn SiteAdapter>> {
    match site_id {
        "onlinejobs_ph" => Some(Box::new(onlinejobs_ph::OnlineJobsPh::with_overrides(overrides))),
        "jobstreet" => Some(Box::new(jobstreet::JobStreet::with_overrides(overrides))),
        _ => adapter_for(site_id),
    }
}

pub fn adapter_for(site_id: &str) -> Option<Box<dyn SiteAdapter>> {
    match site_id {
        "onlinejobs_ph" => Some(Box::new(onlinejobs_ph::OnlineJobsPh::default())),
        "jobstreet" => Some(Box::new(jobstreet::JobStreet::default())),
        "indeed" => Some(Box::new(indeed::Indeed)),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SiteInfo {
    pub id: String,
    pub name: String,
    pub home_url: String,
    pub login_url: String,
    /// False for sites the UI lists but cannot search yet; the Find Jobs
    /// button stays disabled for those.
    pub has_adapter: bool,
}

/// Sites the UI shows but has no adapter for yet. Kept here rather than in
/// the frontend so site metadata has one home.
/// Markers that a page is a bot challenge rather than the content asked for.
///
/// Taken from pages actually served to this app: Indeed answers a plain
/// request with `Security Check - Indeed.com`, and JobStreet with
/// `Attention Required! | Cloudflare`.
const CHALLENGE_MARKERS: &[(&str, &str)] = &[
    ("security check", "a security check"),
    ("attention required", "a Cloudflare block page"),
    ("just a moment", "a Cloudflare interstitial"),
    ("cf-browser-verification", "a Cloudflare verification page"),
    ("/cdn-cgi/challenge-platform", "a Cloudflare challenge"),
    ("px-captcha", "a PerimeterX captcha"),
    ("are you a robot", "a bot check"),
];

/// Name the challenge a page is showing, if it is showing one.
///
/// A challenge parses to zero job cards, which is indistinguishable from a
/// search that genuinely found nothing — so without this the app would
/// report "no jobs" when the truth is "we never saw the listings".
pub fn challenge_kind(html: &str) -> Option<&'static str> {
    // Only the head and the first of the body: the words appear in real job
    // descriptions too ("security check" in a compliance role), and a match
    // deep in the page is far more likely to be content than a challenge.
    let head: String = html.chars().take(4_000).collect::<String>().to_ascii_lowercase();
    CHALLENGE_MARKERS.iter().find(|(needle, _)| head.contains(needle)).map(|(_, label)| *label)
}

/// The registrable part of a URL's host, lowercased: `ph.indeed.com` and
/// `secure.indeed.com` both reduce to `indeed.com`.
///
/// Used to tell whether a captured page actually belongs to the site it is
/// being filed under. Sign-in and results pages routinely sit on different
/// subdomains, so comparing full hosts would reject valid captures.
pub fn base_host(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next()?.split('@').next_back()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let labels: Vec<&str> = host.split('.').collect();
    Some(match labels.len() {
        0 | 1 => host.clone(),
        // Treat a two-part public suffix (co.uk, com.ph) as one label.
        _ if labels.len() >= 3
            && labels[labels.len() - 2].len() <= 3
            && labels[labels.len() - 1].len() <= 3 =>
        {
            labels[labels.len() - 3..].join(".")
        }
        _ => labels[labels.len() - 2..].join("."),
    })
}

pub fn all_sites() -> Vec<SiteInfo> {
    let implemented: Vec<Box<dyn SiteAdapter>> = vec![
        Box::new(onlinejobs_ph::OnlineJobsPh::default()),
        Box::new(jobstreet::JobStreet::default()),
        Box::new(indeed::Indeed),
    ];

    implemented
        .into_iter()
        .map(|a| SiteInfo {
            id: a.id().to_string(),
            name: a.name().to_string(),
            home_url: a.home_url().to_string(),
            login_url: a.login_url().to_string(),
            has_adapter: true,
        })
        .collect()
}

/// Squash the newlines and runs of spaces that HTML formatting leaves behind.
pub(crate) fn tidy(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn tidy_collapses_html_whitespace() {
        assert_eq!(tidy("  Rate: $5\n\n  per   hour <br>\t"), "Rate: $5 per hour <br>");
    }

    #[test]
    fn tidy_of_blank_is_empty() {
        assert_eq!(tidy("   \n\t "), "");
    }
}

#[cfg(test)]
mod host_tests {
    use super::base_host;

    #[test]
    fn subdomains_reduce_to_the_same_site() {
        assert_eq!(base_host("https://ph.indeed.com/jobs?q=dev").as_deref(), Some("indeed.com"));
        assert_eq!(base_host("https://secure.indeed.com/auth").as_deref(), Some("indeed.com"));
        assert_eq!(base_host("https://myjobs.indeed.com/applied").as_deref(), Some("indeed.com"));
    }

    #[test]
    fn different_sites_stay_different() {
        assert_ne!(
            base_host("https://ph.jobstreet.com/jobs"),
            base_host("https://ph.indeed.com/jobs")
        );
        assert_eq!(
            base_host("https://www.onlinejobs.ph/jobseekers").as_deref(),
            Some("onlinejobs.ph")
        );
    }

    #[test]
    fn a_two_part_suffix_keeps_the_registrable_name() {
        // Without this, every .com.ph site would collapse to "com.ph".
        assert_eq!(base_host("https://www.example.com.ph/x").as_deref(), Some("example.com.ph"));
    }

    #[test]
    fn ports_and_credentials_are_ignored() {
        assert_eq!(base_host("http://user@ph.indeed.com:8080/x").as_deref(), Some("indeed.com"));
    }

    #[test]
    fn junk_never_matches_a_real_site() {
        // The value for a non-http URL does not matter; what matters is that
        // it cannot be mistaken for a job board.
        assert_eq!(base_host(""), None);
        for junk in ["about:blank", "chrome://newtab", "data:text/html,x"] {
            assert_ne!(base_host(junk).as_deref(), Some("indeed.com"), "{junk}");
            assert_ne!(base_host(junk).as_deref(), Some("jobstreet.com"), "{junk}");
        }
    }
}

#[cfg(test)]
mod challenge_tests {
    use super::challenge_kind;

    #[test]
    fn recognises_the_pages_these_sites_actually_serve() {
        assert_eq!(
            challenge_kind("<html><head><title>Security Check - Indeed.com</title></head>"),
            Some("a security check")
        );
        assert_eq!(
            challenge_kind("<html><head><title>Attention Required! | Cloudflare</title></head>"),
            Some("a Cloudflare block page")
        );
        assert_eq!(
            challenge_kind("<html><head><title>Just a moment...</title></head>"),
            Some("a Cloudflare interstitial")
        );
    }

    #[test]
    fn a_real_results_page_is_not_a_challenge() {
        let real = concat!(
            "<html><head><title>Developer Jobs in Philippines - Dec 2026 | Jobstreet</title>",
            "</head><body><article data-automation=\"normalJob\">Front-End Developer</article>"
        );
        assert_eq!(challenge_kind(real), None);
    }

    #[test]
    fn a_job_that_mentions_security_checks_is_not_a_challenge() {
        // "security check" is ordinary wording in compliance and IT roles,
        // and it appears far below the head of the document.
        let mut page = String::from("<html><head><title>Security Jobs</title></head><body>");
        page.push_str(&"<article>Developer</article>".repeat(400));
        page.push_str("<p>Perform a security check on each release.</p>");
        assert_eq!(challenge_kind(&page), None);
    }
}
