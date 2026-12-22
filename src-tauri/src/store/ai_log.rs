use crate::ai::{estimate_cost, Provider, Usage};
use crate::error::Result;
use crate::store::db::now;
use serde::Serialize;
use sqlx::{FromRow, SqlitePool};

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AiSpend {
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_input_tokens: i64,
    /// NULL when any logged call had unknown pricing.
    pub cost_usd: Option<f64>,
    /// Calls whose cost could not be priced, so the total above is a floor.
    pub unpriced_calls: i64,
}

pub async fn record(
    pool: &SqlitePool,
    provider: Provider,
    model: &str,
    purpose: &str,
    usage: &Usage,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO ai_call_log
           (provider, model, purpose, input_tokens, output_tokens,
            cached_input_tokens, cost_usd, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(provider.as_str())
    .bind(model)
    .bind(purpose)
    .bind(usage.input_tokens as i64)
    .bind(usage.output_tokens as i64)
    .bind(usage.cached_input_tokens as i64)
    .bind(estimate_cost(provider, model, usage))
    .bind(now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn total(pool: &SqlitePool) -> Result<AiSpend> {
    Ok(sqlx::query_as::<_, AiSpend>(
        "SELECT
           COUNT(*)                                  AS calls,
           COALESCE(SUM(input_tokens), 0)            AS input_tokens,
           COALESCE(SUM(output_tokens), 0)           AS output_tokens,
           COALESCE(SUM(cached_input_tokens), 0)     AS cached_input_tokens,
           SUM(cost_usd)                             AS cost_usd,
           COALESCE(SUM(cost_usd IS NULL), 0)        AS unpriced_calls
         FROM ai_call_log",
    )
    .fetch_one(pool)
    .await?)
}
