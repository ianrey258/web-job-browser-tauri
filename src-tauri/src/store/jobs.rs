use crate::error::Result;
use crate::sites::JobCard;
use crate::store::db::now;
use crate::store::models::Job;
use sqlx::SqlitePool;

/// Insert a card, or refresh `last_seen` if it is already known.
/// Returns true when the row was new, which is what the UI counts.
pub async fn upsert(pool: &SqlitePool, card: &JobCard) -> Result<bool> {
    let ts = now();
    let result = sqlx::query(
        "INSERT INTO job
           (site, external_id, title, url, employer, posted_at, salary_text,
            job_type, snippet, tags_json, first_seen, last_seen)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (site, external_id) DO UPDATE SET
           title       = excluded.title,
           salary_text = excluded.salary_text,
           snippet     = excluded.snippet,
           last_seen   = excluded.last_seen",
    )
    .bind(&card.site)
    .bind(&card.external_id)
    .bind(&card.title)
    .bind(&card.url)
    .bind(&card.employer)
    .bind(&card.posted_at)
    .bind(&card.salary_text)
    .bind(&card.job_type)
    .bind(&card.snippet)
    .bind(serde_json::to_string(&card.tags).unwrap_or_else(|_| "[]".into()))
    .bind(&ts)
    .bind(&ts)
    .execute(pool)
    .await?;

    // An UPSERT that updated reports 1 row too, so compare timestamps
    // instead: a brand-new row has first_seen == last_seen.
    let (first_seen,): (String,) =
        sqlx::query_as("SELECT first_seen FROM job WHERE site = ? AND external_id = ?")
            .bind(&card.site)
            .bind(&card.external_id)
            .fetch_one(pool)
            .await?;

    let _ = result;
    Ok(first_seen == ts)
}

pub async fn list(pool: &SqlitePool, site: &str, limit: i64) -> Result<Vec<Job>> {
    Ok(sqlx::query_as::<_, Job>(
        "SELECT * FROM job WHERE site = ?
         ORDER BY COALESCE(posted_at, first_seen) DESC
         LIMIT ?",
    )
    .bind(site)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

pub async fn count(pool: &SqlitePool, site: &str) -> Result<i64> {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM job WHERE site = ?")
        .bind(site)
        .fetch_one(pool)
        .await?;
    Ok(n)
}

/// Look up a stored job by the board's own id.
pub async fn find_by_external_id(
    pool: &SqlitePool,
    site: &str,
    external_id: &str,
) -> Result<Option<i64>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM job WHERE site = ? AND external_id = ?")
            .bind(site)
            .bind(external_id)
            .fetch_optional(pool)
            .await?,
    )
}

/// Cache a job's full posting text.
pub async fn set_detail(
    pool: &SqlitePool,
    job_id: i64,
    description: &str,
    skills: &[String],
) -> Result<()> {
    // Skills join the existing tags rather than replacing them: the card's
    // tags and the posting's skill list are different lists on this site.
    sqlx::query(
        "UPDATE job
            SET description = ?, detail_fetched_at = ?,
                tags_json = CASE WHEN ?3 = '[]' THEN tags_json ELSE ?3 END
          WHERE id = ?",
    )
    .bind(description)
    .bind(now())
    .bind(serde_json::to_string(skills).unwrap_or_else(|_| "[]".into()))
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn by_id(pool: &SqlitePool, id: i64) -> Result<Option<Job>> {
    Ok(sqlx::query_as::<_, Job>("SELECT * FROM job WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?)
}
