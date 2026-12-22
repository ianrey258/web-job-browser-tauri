//! The "Find Jobs" run: drive the browser across result pages, parse each
//! one with the site adapter, apply the filters the site itself cannot, and
//! store what survives.

use crate::browser::BrowserManager;
use crate::error::{AppError, Result};
use crate::ratelimit;
use crate::sites::{adapter_with, JobCard, SearchFilter};
use crate::store::{applications, jobs, selectors};
use serde::Serialize;

/// Below this a page is too small to have held a results list, so an
/// empty parse says nothing about the selectors.
const STALE_PAGE_BYTES: usize = 20_000;
use sqlx::SqlitePool;

#[derive(Debug, Default, Serialize)]
pub struct FindJobsReport {
    pub pages_fetched: u32,
    pub cards_seen: usize,
    /// Dropped because they fell outside `posted_within_days`.
    pub filtered_out_by_date: usize,
    /// Dropped because the card carried no usable timestamp while a date
    /// filter was active. Reported rather than silently folded into the
    /// count above, so a site that stops emitting dates is visible.
    pub dropped_unknown_date: usize,
    /// Dropped by the job-type tick boxes, on sites whose search URL cannot
    /// express them.
    pub filtered_out_by_job_type: usize,
    pub dropped_unknown_job_type: usize,
    pub stored: usize,
    pub new_jobs: usize,
    pub logged_in: bool,
    /// Set when the site answered with a bot challenge rather than results.
    /// Without this the run would look like a search that found nothing.
    pub challenge: Option<String>,
    /// The first page parsed to nothing, yet was a substantial page that was
    /// not a challenge — which is what a site changing its markup looks
    /// like. "No jobs matched" and "we can no longer read this page" are
    /// the same empty list until something tells them apart.
    pub selectors_may_be_stale: bool,
    /// Cards the board itself marked as already applied to. `None` means
    /// this adapter cannot recognise that marker — which is not the same as
    /// finding none, and must not be shown as "0".
    pub applied_tagged: Option<usize>,
}

pub async fn run(
    browser: &BrowserManager,
    pool: &SqlitePool,
    site_id: &str,
    filter: &SearchFilter,
) -> Result<FindJobsReport> {
    let adapter = adapter_with(site_id, selectors::for_site(pool, site_id).await?)
        .ok_or_else(|| AppError::Other(format!("no adapter for site {site_id:?}")))?;

    let mut report = FindJobsReport::default();
    let mut collected: Vec<JobCard> = Vec::new();

    // Cap the run regardless of what the UI sent: a typo in the page count
    // should not turn into a hundred requests.
    let max_pages = filter.max_pages.clamp(1, 10);

    for page in 1..=max_pages {
        if page > 1 {
            ratelimit::between_pages().await;
        }

        let url = adapter.search_url(filter, page);
        let html = browser
            .load_html_when(&url, adapter.ready_selector(), adapter.ready_timeout_ms())
            .await?;
        report.pages_fetched += 1;

        // A challenge page parses to zero cards, which is indistinguishable
        // from a search that found nothing. Say which it was.
        if let Some(kind) = crate::sites::challenge_kind(&html) {
            tracing::warn!(page, %url, kind, "served a bot challenge instead of results");
            report.challenge = Some(kind.to_string());
            break;
        }

        let cards = adapter.parse_cards(&html)?;
        if cards.is_empty() {
            // Only page one: a later page running out is just the end of
            // the results.
            if page == 1 && html.len() > STALE_PAGE_BYTES {
                tracing::warn!(%url, bytes = html.len(), "a full page parsed to zero cards");
                report.selectors_may_be_stale = true;
            }
            // Either the results ran out or the markup moved. Either way
            // there is nothing to gain from the remaining pages.
            tracing::info!(page, %url, "no cards parsed; stopping early");
            break;
        }
        report.cards_seen += cards.len();
        collected.extend(cards);
    }

    // The login probe is informational: on onlinejobs.ph the listing is
    // public, and only applying needs a session.
    report.logged_in = browser
        .probe_bool(adapter.logged_in_probe())
        .await
        .unwrap_or(false);

    if adapter.flags_applied_cards() {
        report.applied_tagged = Some(0);
    }

    let kept = apply_date_filter(collected, filter.posted_within_days, &mut report);
    let kept = if adapter.filters_job_type_server_side() {
        kept
    } else {
        apply_job_type_filter(kept, filter, &mut report)
    };

    for card in &kept {
        if jobs::upsert(pool, card).await? {
            report.new_jobs += 1;
        }
        report.stored += 1;

        // The board flagged this card as one the user already applied to.
        // Recorded as it is read, so no extra page load is needed and the
        // flag cannot drift from the listing it came from.
        if card.applied {
            if let Some(job_id) =
                jobs::find_by_external_id(pool, &card.site, &card.external_id).await?
            {
                // The card says *that* you applied, never *when*, so the
                // date stays unknown rather than being stamped with today.
                applications::mark_from_site(pool, job_id, Some("applied"), None).await?;
                *report.applied_tagged.get_or_insert(0) += 1;
            }
        }
    }

    Ok(report)
}

/// onlinejobs.ph has no date parameter, so recency is enforced here.
fn apply_date_filter(
    cards: Vec<JobCard>,
    within_days: Option<u32>,
    report: &mut FindJobsReport,
) -> Vec<JobCard> {
    let Some(days) = within_days else {
        return cards;
    };
    let cutoff = chrono::Utc::now() - chrono::Duration::days(days as i64);

    cards
        .into_iter()
        .filter(|c| match c.posted_at.as_deref().and_then(parse_rfc3339) {
            Some(posted) => {
                let keep = posted >= cutoff;
                if !keep {
                    report.filtered_out_by_date += 1;
                }
                keep
            }
            None => {
                // The user asked for recent postings; a card we cannot date
                // cannot be shown to satisfy that.
                report.dropped_unknown_date += 1;
                false
            }
        })
        .collect()
}

/// Apply the job-type tick boxes to parsed cards.
///
/// Used where the site's search URL has no work-type parameter we can rely
/// on — JobStreet's are React-generated runtime names — so the only honest
/// place to filter is on the type each card states.
fn apply_job_type_filter(
    cards: Vec<JobCard>,
    filter: &SearchFilter,
    report: &mut FindJobsReport,
) -> Vec<JobCard> {
    if !(filter.full_time || filter.part_time || filter.gig) {
        return cards;
    }

    cards
        .into_iter()
        .filter(|c| match c.job_type.as_deref() {
            Some(t) => {
                let keep = (filter.full_time && t == "full-time")
                    || (filter.part_time && t == "part-time")
                    // "gig" is this app's word for the short-term bucket;
                    // sites spell it contract, casual, or gig.
                    || (filter.gig && matches!(t, "gig" | "contract" | "casual"));
                if !keep {
                    report.filtered_out_by_job_type += 1;
                }
                keep
            }
            None => {
                report.dropped_unknown_job_type += 1;
                false
            }
        })
        .collect()
}

fn parse_rfc3339(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, posted: Option<&str>) -> JobCard {
        JobCard {
            site: "onlinejobs_ph".into(),
            external_id: id.into(),
            title: format!("Job {id}"),
            url: format!("https://example.com/{id}"),
            employer: None,
            posted_at: posted.map(str::to_string),
            salary_text: None,
            job_type: None,
            snippet: None,
            tags: vec![],
            applied: false,
        }
    }

    fn ago(days: i64) -> String {
        (chrono::Utc::now() - chrono::Duration::days(days)).to_rfc3339()
    }

    #[test]
    fn no_filter_keeps_everything_including_undated() {
        let mut r = FindJobsReport::default();
        let kept = apply_date_filter(
            vec![card("1", Some(&ago(400))), card("2", None)],
            None,
            &mut r,
        );
        assert_eq!(kept.len(), 2);
        assert_eq!(r.dropped_unknown_date, 0);
    }

    #[test]
    fn keeps_only_postings_inside_the_window() {
        let mut r = FindJobsReport::default();
        let kept = apply_date_filter(
            vec![card("fresh", Some(&ago(2))), card("stale", Some(&ago(30)))],
            Some(7),
            &mut r,
        );
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].external_id, "fresh");
        assert_eq!(r.filtered_out_by_date, 1);
    }

    #[test]
    fn undated_cards_are_dropped_and_counted_separately() {
        let mut r = FindJobsReport::default();
        let kept = apply_date_filter(vec![card("x", None)], Some(7), &mut r);
        assert!(kept.is_empty());
        assert_eq!(r.dropped_unknown_date, 1);
        assert_eq!(r.filtered_out_by_date, 0, "must not be conflated");
    }

    fn typed(id: &str, job_type: Option<&str>) -> JobCard {
        JobCard { job_type: job_type.map(str::to_string), ..card(id, None) }
    }

    #[test]
    fn no_job_type_ticked_keeps_everything() {
        let mut r = FindJobsReport::default();
        let kept = apply_job_type_filter(
            vec![typed("a", Some("full-time")), typed("b", None)],
            &SearchFilter::default(),
            &mut r,
        );
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn keeps_only_the_ticked_types() {
        let mut r = FindJobsReport::default();
        let filter = SearchFilter { full_time: true, ..Default::default() };
        let kept = apply_job_type_filter(
            vec![typed("ft", Some("full-time")), typed("pt", Some("part-time"))],
            &filter,
            &mut r,
        );
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].external_id, "ft");
        assert_eq!(r.filtered_out_by_job_type, 1);
    }

    #[test]
    fn gig_covers_the_short_term_spellings_across_sites() {
        let mut r = FindJobsReport::default();
        let filter = SearchFilter { gig: true, ..Default::default() };
        let kept = apply_job_type_filter(
            vec![
                typed("a", Some("gig")),
                typed("b", Some("contract")),
                typed("c", Some("casual")),
                typed("d", Some("full-time")),
            ],
            &filter,
            &mut r,
        );
        assert_eq!(kept.len(), 3);
        assert_eq!(r.filtered_out_by_job_type, 1);
    }

    #[test]
    fn unknown_job_type_is_dropped_and_counted_separately() {
        let mut r = FindJobsReport::default();
        let filter = SearchFilter { full_time: true, ..Default::default() };
        let kept = apply_job_type_filter(vec![typed("x", None)], &filter, &mut r);
        assert!(kept.is_empty());
        assert_eq!(r.dropped_unknown_job_type, 1);
        assert_eq!(r.filtered_out_by_job_type, 0, "must not be conflated");
    }

    #[test]
    fn an_unparseable_timestamp_counts_as_unknown() {
        let mut r = FindJobsReport::default();
        let kept = apply_date_filter(vec![card("x", Some("last tuesday"))], Some(7), &mut r);
        assert!(kept.is_empty());
        assert_eq!(r.dropped_unknown_date, 1);
    }
}
