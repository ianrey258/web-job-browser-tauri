//! Stored selector repairs.

use crate::error::Result;
use crate::sites::selectors::Overrides;
use crate::store::db::now;
use serde::Serialize;
use sqlx::SqlitePool;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Override {
    pub id: i64,
    pub site: String,
    pub field: String,
    pub selector: String,
    pub replaced: String,
    pub verified_matches: i64,
    pub created_at: String,
}

/// Repairs in the shape the adapters want.
pub async fn for_site(pool: &SqlitePool, site: &str) -> Result<Overrides> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT field, selector FROM selector_override WHERE site = ?")
            .bind(site)
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

pub async fn list(pool: &SqlitePool, site: &str) -> Result<Vec<Override>> {
    Ok(sqlx::query_as::<_, Override>(
        "SELECT * FROM selector_override WHERE site = ? ORDER BY field",
    )
    .bind(site)
    .fetch_all(pool)
    .await?)
}

pub async fn save(
    pool: &SqlitePool,
    site: &str,
    field: &str,
    selector: &str,
    replaced: &str,
    verified_matches: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO selector_override
           (site, field, selector, replaced, verified_matches, created_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (site, field) DO UPDATE SET
           selector         = excluded.selector,
           verified_matches = excluded.verified_matches,
           created_at       = excluded.created_at",
    )
    .bind(site)
    .bind(field)
    .bind(selector)
    .bind(replaced)
    .bind(verified_matches)
    .bind(now())
    .execute(pool)
    .await?;
    Ok(())
}

/// Drop a repair and fall back to the bundled selector.
pub async fn revert(pool: &SqlitePool, site: &str, field: &str) -> Result<bool> {
    let n = sqlx::query("DELETE FROM selector_override WHERE site = ? AND field = ?")
        .bind(site)
        .bind(field)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(n > 0)
}
