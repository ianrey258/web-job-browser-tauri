use crate::error::Result;
use crate::store::db::now;
use crate::store::models::{Job, ScoredJob};
use sqlx::SqlitePool;

/// One score to write.
///
/// A struct rather than eight positional arguments: `reasons` and
/// `concerns` are adjacent `&str`s, so swapping them would compile cleanly
/// and quietly file every explanation under the wrong heading.
pub struct NewScore<'a> {
    pub job_id: i64,
    pub profile_id: i64,
    pub score: i64,
    pub reasons: &'a str,
    pub concerns: &'a str,
    pub model: &'a str,
    pub fingerprint: &'a str,
}

pub async fn upsert(pool: &SqlitePool, s: NewScore<'_>) -> Result<()> {
    sqlx::query(
        "INSERT INTO job_score
           (job_id, profile_id, score, reasons, concerns, model, created_at,
            profile_fingerprint)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (job_id, profile_id) DO UPDATE SET
           score               = excluded.score,
           reasons             = excluded.reasons,
           concerns            = excluded.concerns,
           model               = excluded.model,
           created_at          = excluded.created_at,
           profile_fingerprint = excluded.profile_fingerprint",
    )
    .bind(s.job_id)
    .bind(s.profile_id)
    .bind(s.score)
    .bind(s.reasons)
    .bind(s.concerns)
    .bind(s.model)
    .bind(now())
    .bind(s.fingerprint)
    .execute(pool)
    .await?;
    Ok(())
}

/// Jobs a ranking run must score: never scored, or last scored against a
/// different portfolio. The second case is what makes adding a CV actually
/// change the results instead of quietly leaving the old numbers in place.
pub async fn needs_scoring(
    pool: &SqlitePool,
    site: &str,
    profile_id: i64,
    fingerprint: &str,
    limit: i64,
) -> Result<Vec<Job>> {
    Ok(sqlx::query_as::<_, Job>(
        "SELECT j.* FROM job j
         LEFT JOIN job_score s ON s.job_id = j.id AND s.profile_id = ?
         WHERE j.site = ?
           AND (s.id IS NULL OR s.profile_fingerprint <> ?)
         ORDER BY COALESCE(j.posted_at, j.first_seen) DESC
         LIMIT ?",
    )
    .bind(profile_id)
    .bind(site)
    .bind(fingerprint)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// How many stored scores for this site were computed against a different
/// portfolio. Reported before a run so the extra cost is not a surprise.
pub async fn count_stale(
    pool: &SqlitePool,
    site: &str,
    profile_id: i64,
    fingerprint: &str,
) -> Result<usize> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM job_score s
         JOIN job j ON j.id = s.job_id
         WHERE s.profile_id = ? AND j.site = ? AND s.profile_fingerprint <> ?",
    )
    .bind(profile_id)
    .bind(site)
    .bind(fingerprint)
    .fetch_one(pool)
    .await?;
    Ok(n as usize)
}

/// Jobs with their score for this profile, best first. Unscored jobs sort
/// last rather than being hidden, so nothing silently disappears.
pub async fn ranked(
    pool: &SqlitePool,
    site: &str,
    profile_id: i64,
    fingerprint: &str,
    limit: i64,
) -> Result<Vec<ScoredJob>> {
    Ok(sqlx::query_as::<_, ScoredJob>(
        "SELECT j.*, s.score, s.reasons, s.concerns, s.model AS scored_by,
                CASE WHEN s.id IS NULL THEN 0
                     WHEN s.profile_fingerprint <> ?2 THEN 1
                     ELSE 0 END AS stale,
                a.status AS app_status, a.applied_at,
                a.source AS mark_source
         FROM job j
         LEFT JOIN job_score s ON s.job_id = j.id AND s.profile_id = ?1
         LEFT JOIN application a ON a.job_id = j.id
         WHERE j.site = ?3
         ORDER BY s.score IS NULL, s.score DESC,
                  COALESCE(j.posted_at, j.first_seen) DESC
         LIMIT ?4",
    )
    .bind(profile_id)
    .bind(fingerprint)
    .bind(site)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}
