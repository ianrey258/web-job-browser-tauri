//! What the user has done about a job: applied, skipped, or nothing yet.

use crate::error::Result;
use crate::store::db::now;
use sqlx::SqlitePool;

/// Record what the job board says about a job.
///
/// `status = None` clears the mark — the board no longer lists it, so
/// neither should we. Nothing else writes here: the user does not mark jobs
/// by hand, the board is the only source.
pub async fn mark_from_site(
    pool: &SqlitePool,
    job_id: i64,
    status: Option<&str>,
    applied_at: Option<&str>,
) -> Result<()> {
    let Some(status) = status else {
        sqlx::query("DELETE FROM application WHERE job_id = ?")
            .bind(job_id)
            .execute(pool)
            .await?;
        return Ok(());
    };

    let ts = now();
    // Only ever the board's own date. A search card states *that* you
    // applied and never *when*, and today's date would be a fabrication —
    // so an unknown date stays NULL.
    let applied_at = (status == "applied").then_some(applied_at).flatten();

    sqlx::query(
        "INSERT INTO application
           (job_id, status, applied_at, source, created_at, updated_at)
         VALUES (?, ?, ?, 'site', ?, ?)
         ON CONFLICT (job_id) DO UPDATE SET
           status     = excluded.status,
           -- A later sighting without a date must not erase a date an
           -- earlier one supplied.
           applied_at = CASE
                          WHEN excluded.status <> 'applied' THEN NULL
                          ELSE COALESCE(excluded.applied_at, application.applied_at)
                        END,
           source     = 'site',
           updated_at = excluded.updated_at",
    )
    .bind(job_id)
    .bind(status)
    .bind(applied_at)
    .bind(&ts)
    .bind(&ts)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::db::tests::db;

    async fn seed_job(pool: &SqlitePool, external_id: &str) -> i64 {
        // RETURNING, not last_insert_rowid(): that is per-connection, and a
        // pool hands the follow-up query a different connection, which
        // returns 0 and quietly breaks the foreign key.
        sqlx::query_scalar(
            "INSERT INTO job (site, external_id, title, url, tags_json,
                              first_seen, last_seen)
             VALUES ('onlinejobs_ph', ?, 'Dev', 'https://x/1', '[]', ?, ?)
             RETURNING id",
        )
        .bind(external_id)
        .bind(now())
        .bind(now())
        .fetch_one(pool)
        .await
        .unwrap()
    }

    /// A row as it exists from before the board sync replaced hand marking.
    async fn seed_legacy_manual(pool: &SqlitePool, job_id: i64, status: &str, applied_at: &str) {
        sqlx::query(
            "INSERT INTO application
               (job_id, status, note, applied_at, source, created_at, updated_at)
             VALUES (?, ?, 'referred by Ana', ?, 'manual', ?, ?)",
        )
        .bind(job_id)
        .bind(status)
        .bind(if status == "applied" { Some(applied_at) } else { None })
        .bind(now())
        .bind(now())
        .execute(pool)
        .await
        .unwrap();
    }

    async fn row(pool: &SqlitePool, job_id: i64) -> Option<(String, Option<String>, String)> {
        sqlx::query_as("SELECT status, applied_at, source FROM application WHERE job_id = ?")
            .bind(job_id)
            .fetch_optional(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_board_application_is_recorded_with_its_own_date() {
        let (db, _g) = db("app-board-date").await;
        let job = seed_job(db.pool(), "a").await;

        mark_from_site(db.pool(), job, Some("applied"), Some("2026-11-02T08:00:00Z"))
            .await
            .unwrap();

        let (status, applied_at, source) = row(db.pool(), job).await.expect("row");
        assert_eq!(status, "applied");
        assert_eq!(applied_at.as_deref(), Some("2026-11-02T08:00:00Z"));
        assert_eq!(source, "site");
    }

    #[tokio::test]
    async fn an_unknown_date_stays_unknown_rather_than_becoming_today() {
        // A search card states *that* you applied, never *when*. Stamping
        // today would invent a fact, and it would look no different from a
        // real date once stored.
        let (db, _g) = db("app-no-date").await;
        let job = seed_job(db.pool(), "a").await;

        mark_from_site(db.pool(), job, Some("applied"), None).await.unwrap();

        let (status, applied_at, _) = row(db.pool(), job).await.unwrap();
        assert_eq!(status, "applied");
        assert_eq!(applied_at, None);
    }

    #[tokio::test]
    async fn seeing_a_card_again_does_not_erase_a_known_date() {
        let (db, _g) = db("app-keep-date").await;
        let job = seed_job(db.pool(), "a").await;

        mark_from_site(db.pool(), job, Some("applied"), Some("2026-10-01T00:00:00Z"))
            .await
            .unwrap();
        mark_from_site(db.pool(), job, Some("applied"), None).await.unwrap();

        assert_eq!(row(db.pool(), job).await.unwrap().1.as_deref(), Some("2026-10-01T00:00:00Z"));
    }

    #[tokio::test]
    async fn the_board_date_replaces_a_hand_made_guess() {
        // The legacy row guessed "today"; the board knows the real date.
        let (db, _g) = db("app-board-wins").await;
        let job = seed_job(db.pool(), "a").await;
        seed_legacy_manual(db.pool(), job, "applied", "2026-12-20T00:00:00Z").await;

        mark_from_site(db.pool(), job, Some("applied"), Some("2026-10-01T00:00:00Z"))
            .await
            .unwrap();

        let (_, applied_at, source) = row(db.pool(), job).await.unwrap();
        assert_eq!(applied_at.as_deref(), Some("2026-10-01T00:00:00Z"));
        assert_eq!(source, "site", "a confirmed row is no longer hand-made");
    }

    #[tokio::test]
    async fn the_board_overrides_a_job_that_was_skipped_by_hand() {
        let (db, _g) = db("app-unskip").await;
        let job = seed_job(db.pool(), "a").await;
        seed_legacy_manual(db.pool(), job, "skipped", "").await;

        mark_from_site(db.pool(), job, Some("applied"), None).await.unwrap();

        let (status, applied_at, source) = row(db.pool(), job).await.unwrap();
        assert_eq!(status, "applied");
        assert_eq!(source, "site");
        assert_eq!(applied_at, None, "the card gave no date to record");
    }

    #[tokio::test]
    async fn a_sync_keeps_the_note_from_a_legacy_row() {
        let (db, _g) = db("app-keeps-note").await;
        let job = seed_job(db.pool(), "a").await;
        seed_legacy_manual(db.pool(), job, "applied", "2026-12-20T00:00:00Z").await;

        mark_from_site(db.pool(), job, Some("applied"), None).await.unwrap();

        let note: String = sqlx::query_scalar("SELECT note FROM application WHERE job_id = ?")
            .bind(job)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(note, "referred by Ana");
    }

    #[tokio::test]
    async fn clearing_removes_the_row() {
        let (db, _g) = db("app-clear").await;
        let job = seed_job(db.pool(), "a").await;

        mark_from_site(db.pool(), job, Some("applied"), None).await.unwrap();
        mark_from_site(db.pool(), job, None, None).await.unwrap();

        assert!(row(db.pool(), job).await.is_none());
    }

    #[tokio::test]
    async fn an_unknown_status_is_refused_by_the_schema() {
        // The CHECK constraint is the guard; nothing in Rust re-states the
        // list, so the two can never drift apart.
        let (db, _g) = db("app-bad-status").await;
        let job = seed_job(db.pool(), "a").await;

        assert!(mark_from_site(db.pool(), job, Some("nonsense"), None).await.is_err());
        assert!(row(db.pool(), job).await.is_none());
    }

    #[tokio::test]
    async fn a_legacy_hand_made_row_keeps_its_source_until_the_board_confirms_it() {
        // This is what lets the UI show "Applied (by you)" differently.
        let (db, _g) = db("app-legacy-source").await;
        let job = seed_job(db.pool(), "a").await;
        seed_legacy_manual(db.pool(), job, "applied", "2026-12-20T00:00:00Z").await;

        assert_eq!(row(db.pool(), job).await.unwrap().2, "manual");
    }
}
