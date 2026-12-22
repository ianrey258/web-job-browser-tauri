//! What the app did, written for a person to read.

use crate::error::Result;
use crate::store::db::now;
use serde::Serialize;
use sqlx::SqlitePool;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Activity {
    pub id: i64,
    pub at: String,
    pub kind: String,
    pub site: Option<String>,
    pub summary: String,
    pub detail_json: Option<String>,
    pub ok: bool,
}

/// Record one thing that happened.
///
/// Logging must never be the reason an operation fails, so a write error is
/// reported and swallowed rather than propagated to the caller.
pub async fn record<T: Serialize>(
    pool: &SqlitePool,
    kind: &str,
    site: Option<&str>,
    summary: &str,
    detail: Option<&T>,
    ok: bool,
) {
    let detail_json = detail.and_then(|d| serde_json::to_string(d).ok());
    let result = sqlx::query(
        "INSERT INTO activity (at, kind, site, summary, detail_json, ok)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(now())
    .bind(kind)
    .bind(site)
    .bind(summary)
    .bind(detail_json)
    .bind(ok)
    .execute(pool)
    .await;

    if let Err(e) = result {
        tracing::warn!(%e, kind, summary, "could not write to the activity log");
    }
}

/// Newest first.
pub async fn recent(pool: &SqlitePool, limit: i64) -> Result<Vec<Activity>> {
    Ok(
        sqlx::query_as::<_, Activity>("SELECT * FROM activity ORDER BY at DESC, id DESC LIMIT ?")
            .bind(limit)
            .fetch_all(pool)
            .await?,
    )
}

/// Drop everything. Offered because the log accumulates and is the user's
/// own record of their job hunt.
pub async fn clear(pool: &SqlitePool) -> Result<u64> {
    Ok(sqlx::query("DELETE FROM activity").execute(pool).await?.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::db::tests::db;

    #[derive(Serialize)]
    struct Report {
        found: u32,
    }

    #[tokio::test]
    async fn newest_entries_come_first() {
        let (db, _g) = db("activity-order").await;
        for n in 0..3 {
            record::<()>(db.pool(), "search", Some("jobstreet"), &format!("run {n}"), None, true)
                .await;
        }
        let rows = recent(db.pool(), 10).await.unwrap();
        assert_eq!(rows.len(), 3);
        // Same-second writes are ordered by id, so the newest is still first.
        assert_eq!(rows[0].summary, "run 2");
        assert_eq!(rows[2].summary, "run 0");
    }

    #[tokio::test]
    async fn a_failed_run_is_kept_not_dropped() {
        // "It did not work" is the most useful line in a log.
        let (db, _g) = db("activity-failure").await;
        record::<()>(db.pool(), "search", Some("indeed"), "Search failed: blocked", None, false)
            .await;

        let rows = recent(db.pool(), 10).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].ok);
        assert!(rows[0].summary.contains("blocked"));
    }

    #[tokio::test]
    async fn the_detail_is_stored_as_json_for_the_expanded_view() {
        let (db, _g) = db("activity-detail").await;
        record(db.pool(), "search", None, "ok", Some(&Report { found: 7 }), true).await;

        let rows = recent(db.pool(), 10).await.unwrap();
        assert_eq!(rows[0].detail_json.as_deref(), Some(r#"{"found":7}"#));
    }

    #[tokio::test]
    async fn an_entry_without_a_detail_stores_null_rather_than_the_string_null() {
        let (db, _g) = db("activity-nodetail").await;
        record::<()>(db.pool(), "capture", None, "captured", None, true).await;
        assert_eq!(recent(db.pool(), 10).await.unwrap()[0].detail_json, None);
    }

    #[tokio::test]
    async fn clearing_reports_how_much_it_removed() {
        let (db, _g) = db("activity-clear").await;
        for _ in 0..4 {
            record::<()>(db.pool(), "rank", None, "x", None, true).await;
        }
        assert_eq!(clear(db.pool()).await.unwrap(), 4);
        assert!(recent(db.pool(), 10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_logging_failure_never_breaks_the_caller() {
        // The pool is closed, so the insert cannot succeed. `record`
        // returns nothing and must not panic: logging is never the reason
        // a search fails.
        let (db, _g) = db("activity-closed").await;
        db.pool().close().await;
        record::<()>(db.pool(), "search", None, "after close", None, true).await;
    }
}
