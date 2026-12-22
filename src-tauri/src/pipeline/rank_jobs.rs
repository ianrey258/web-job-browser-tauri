//! Score stored jobs against the active profile.
//!
//! Deliberately *not* an AI pass over every card: Phase 2's deterministic
//! date filter already cut the list, and jobs keep their score, so a run only
//! pays for what is new.

use crate::ai::{prompts, AiClient, Completion};
use crate::browser::BrowserManager;
use crate::error::{AppError, Result};
use crate::pipeline::extract;
use crate::store::{ai_log, models::Job, profile, scores};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

/// Jobs per request. Large enough that the cached profile prefix is amortised
/// over real work, small enough that one bad response does not cost a whole
/// run.
const BATCH: usize = 20;
// A ceiling, not a reservation: raising it costs nothing unless the model
// actually writes that much. It was 8,000, which the thinking tokens alone
// could exhaust on a twenty-job batch, truncating the JSON mid-string.
const MAX_TOKENS: u32 = 32_000;

/// A ceiling on retries. Splitting is the right response to one bad reply,
/// but an endpoint that never returns JSON would otherwise be re-asked once
/// per job — paying for a run that was never going to work.
const MAX_SPLITS: usize = 12;

#[derive(Debug, Default, Serialize)]
pub struct RankReport {
    pub scored: usize,
    /// Of those, how many already had a score that was computed against a
    /// different portfolio. Surfaced so the extra spend is explained.
    pub rescored_after_profile_change: usize,
    pub batches: usize,
    /// How many times a batch had to be split because the answer did not fit.
    /// Visible so a persistently small ceiling shows up rather than just
    /// costing extra requests.
    pub split_retries: usize,
    pub skipped_no_profile_text: bool,
    pub extracted_sources: usize,
    pub unsupported_sources: Vec<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
    pub cost_usd: Option<f64>,
    /// True when the provider's pricing is unknown, so `cost_usd` is absent
    /// rather than zero.
    pub cost_unknown: bool,
}

#[derive(Debug, Deserialize)]
struct Rankings {
    rankings: Vec<Ranking>,
}

#[derive(Debug, Deserialize)]
struct Ranking {
    external_id: String,
    score: i64,
    #[serde(default)]
    reasons: String,
    #[serde(default)]
    concerns: String,
}

pub async fn run(
    client: &AiClient,
    model: &str,
    browser: &BrowserManager,
    pool: &SqlitePool,
    site: &str,
    limit: i64,
) -> Result<RankReport> {
    let mut report = RankReport::default();

    let active = profile::active(pool).await?.ok_or(AppError::NoActiveProfile)?;
    let sources = profile::sources(pool, active.id).await?;

    // Pull text for any source that still has none; without this the model
    // would silently score against an empty profile.
    let extracted = extract::run(browser, pool, &sources).await?;
    report.extracted_sources = extracted.extracted;
    report.unsupported_sources = extracted.unsupported;

    let sources = profile::sources(pool, active.id).await?;
    let system = prompts::rank_system(&sources);
    if !sources.iter().any(|s| s.extracted_text.as_deref().is_some_and(|t| !t.trim().is_empty())) {
        report.skipped_no_profile_text = true;
        return Ok(report);
    }

    // Fingerprint the whole cached prefix, not just the profile text: a
    // rubric change invalidates old scores for the same reason a CV does.
    let fingerprint = fingerprint_of(&system);
    let jobs = scores::needs_scoring(pool, site, active.id, &fingerprint, limit).await?;
    report.rescored_after_profile_change =
        scores::count_stale(pool, site, active.id, &fingerprint).await?;
    let schema = prompts::rank_schema();

    // A work stack rather than a plain loop, so a batch whose answer did not
    // fit can be split and put back. Reversed because popping takes from the
    // end and the first jobs should still be scored first.
    let mut queue: Vec<&[Job]> = jobs.chunks(BATCH).rev().collect();

    while let Some(batch) = queue.pop() {
        let result = client
            .complete(
                model,
                &Completion {
                    system: system.clone(),
                    user: prompts::rank_user(batch),
                    max_tokens: MAX_TOKENS,
                    json_schema: Some(schema.clone()),
                },
            )
            .await?;

        report.batches += 1;
        report.input_tokens += result.usage.input_tokens;
        report.output_tokens += result.usage.output_tokens;
        report.cached_input_tokens += result.usage.cached_input_tokens;

        ai_log::record(pool, client.provider(), &result.model, "rank_jobs", &result.usage).await?;
        match result.cost(client.provider()) {
            Some(c) => *report.cost_usd.get_or_insert(0.0) += c,
            None => report.cost_unknown = true,
        }

        // A reply with no JSON anywhere is a different failure from a reply
        // whose JSON is the wrong shape, and only the first is worth
        // retrying: some endpoints honour the JSON request unreliably, and
        // a shorter batch gives the model less room to drift into prose.
        if crate::ai::find_json(&result.text).is_none() {
            if batch.len() > 1 && report.split_retries < MAX_SPLITS {
                let mid = batch.len() / 2;
                queue.push(&batch[mid..]);
                queue.push(&batch[..mid]);
                report.split_retries += 1;
                tracing::warn!(jobs = batch.len(), "no JSON in the reply; splitting the batch");
                continue;
            }
            return Err(AppError::Other(format!(
                "The model replied in prose instead of JSON, even for a single \
                 job. This endpoint is not honouring the JSON format request. \
                 It said: {}",
                result.text.chars().take(300).collect::<String>()
            )));
        }

        // Checked before parsing: truncated JSON fails with a syntax error
        // that points at the cut, which tells the user nothing about why.
        if result.truncated {
            if batch.len() > 1 && report.split_retries < MAX_SPLITS {
                let mid = batch.len() / 2;
                queue.push(&batch[mid..]);
                queue.push(&batch[..mid]);
                report.split_retries += 1;
                tracing::warn!(
                    jobs = batch.len(),
                    "the answer hit the output ceiling; splitting the batch"
                );
                continue;
            }
            return Err(AppError::Other(format!(
                "The model ran out of room describing one job ({}) and the \
                 answer was cut off. Its reasoning alone filled {} tokens. \
                 Try a model with a larger output limit.",
                batch[0].external_id, result.usage.output_tokens
            )));
        }

        report.scored +=
            store_batch(pool, active.id, batch, &result.text, &result.model, &fingerprint).await?;
    }

    Ok(report)
}

/// Match the model's rankings back to jobs by `external_id`.
///
/// Anything the model invented or omitted is dropped rather than guessed at:
/// an id we did not send has no job to attach to, and a missing one simply
/// stays unscored and gets picked up by the next run.
/// A short, stable digest of the prompt prefix a score was produced from.
fn fingerprint_of(system: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(system.as_bytes());
    // 16 hex chars is plenty to tell two portfolios apart and keeps the
    // column readable when inspecting the database by hand.
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The fingerprint the stored scores are compared against — the digest the
/// next ranking run would produce if nothing changed.
pub async fn current_fingerprint(pool: &SqlitePool, profile_id: i64) -> Result<String> {
    let sources = profile::sources(pool, profile_id).await?;
    Ok(fingerprint_of(&prompts::rank_system(&sources)))
}

async fn store_batch(
    pool: &SqlitePool,
    profile_id: i64,
    batch: &[Job],
    response: &str,
    model: &str,
    fingerprint: &str,
) -> Result<usize> {
    let parsed: Rankings = serde_json::from_str(response).map_err(|e| {
        AppError::Other(format!(
            "the model returned JSON, but not in the shape asked for ({e}). \
             First 200 chars: {}",
            response.chars().take(200).collect::<String>()
        ))
    })?;

    let mut stored = 0;
    for ranking in parsed.rankings {
        let Some(job) = batch.iter().find(|j| j.external_id == ranking.external_id) else {
            tracing::warn!(id = %ranking.external_id, "model returned an unknown job id");
            continue;
        };
        scores::upsert(
            pool,
            scores::NewScore {
                job_id: job.id,
                profile_id,
                score: ranking.score.clamp(0, 100),
                reasons: &ranking.reasons,
                concerns: &ranking.concerns,
                model,
                fingerprint,
            },
        )
        .await?;
        stored += 1;
    }
    Ok(stored)
}

#[cfg(test)]
mod tests {
    /// A batch that does not fit is halved until it does, so the split
    /// schedule must cover every job exactly once and in order.
    fn split_schedule(total: usize, batch: usize, fits: usize) -> Vec<usize> {
        let jobs: Vec<usize> = (0..total).collect();
        let mut queue: Vec<&[usize]> = jobs.chunks(batch).rev().collect();
        let mut scored = Vec::new();
        let mut guard = 0;

        while let Some(b) = queue.pop() {
            guard += 1;
            assert!(guard < 1_000, "the split loop did not terminate");
            if b.len() > fits && b.len() > 1 {
                let mid = b.len() / 2;
                queue.push(&b[mid..]);
                queue.push(&b[..mid]);
                continue;
            }
            scored.extend_from_slice(b);
        }
        scored
    }

    #[test]
    fn splitting_scores_every_job_exactly_once_and_in_order() {
        for fits in [1, 2, 3, 7, 20] {
            let got = split_schedule(50, 20, fits);
            assert_eq!(got, (0..50).collect::<Vec<_>>(), "fits={fits}");
        }
    }

    #[test]
    fn a_batch_that_fits_is_never_split() {
        let jobs: Vec<usize> = (0..20).collect();
        let mut queue: Vec<&[usize]> = jobs.chunks(20).rev().collect();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.pop().unwrap().len(), 20);
    }

    #[test]
    fn an_uneven_batch_still_covers_the_tail() {
        // 23 jobs at batch 20 leaves a 3-job remainder; halving 20 gives
        // 10 and 10, then 5s — no job may fall between the splits.
        assert_eq!(split_schedule(23, 20, 4), (0..23).collect::<Vec<_>>());
    }

    #[test]
    fn a_single_job_is_never_split_into_nothing() {
        // The loop must stop at one job rather than recursing on an empty
        // slice forever; the caller reports an error instead.
        assert_eq!(split_schedule(1, 20, 1), vec![0]);
    }

    use super::{fingerprint_of, Rankings};

    #[test]
    fn a_changed_portfolio_changes_the_fingerprint() {
        // This is what makes adding a CV re-score existing jobs instead of
        // leaving stale numbers that look current.
        let thin = fingerprint_of("PROFILE: web developer");
        let full = fingerprint_of("PROFILE: web developer\nCV: eight years React...");
        assert_ne!(thin, full);
        assert_eq!(thin, fingerprint_of("PROFILE: web developer"), "must be stable");
        assert_eq!(thin.len(), 16);
    }

    #[test]
    fn the_empty_default_never_matches_a_real_fingerprint() {
        // Rows written before migration 0004 carry '', so they must count
        // as stale rather than accidentally matching.
        assert_ne!(fingerprint_of(""), "");
    }

    #[test]
    fn parses_a_well_formed_response() {
        let json = r#"{"rankings":[{"external_id":"1","score":87,
            "reasons":"React overlap","concerns":"No Shopify"}]}"#;
        let parsed: Rankings = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.rankings.len(), 1);
        assert_eq!(parsed.rankings[0].score, 87);
    }

    #[test]
    fn tolerates_missing_reason_fields() {
        let json = r#"{"rankings":[{"external_id":"1","score":50}]}"#;
        let parsed: Rankings = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.rankings[0].reasons, "");
        assert_eq!(parsed.rankings[0].concerns, "");
    }

    #[test]
    fn rejects_a_response_that_is_not_rankings() {
        assert!(serde_json::from_str::<Rankings>(r#"{"result":"ok"}"#).is_err());
    }
}
