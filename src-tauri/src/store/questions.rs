use crate::error::Result;
use crate::store::db::now;
use crate::store::models::{question_key, NewTemplateQuestion, TemplateQuestion};
use sqlx::SqlitePool;

pub async fn list(pool: &SqlitePool) -> Result<Vec<TemplateQuestion>> {
    Ok(sqlx::query_as::<_, TemplateQuestion>(
        "SELECT * FROM template_question ORDER BY use_count DESC, question_text",
    )
    .fetch_all(pool)
    .await?)
}

/// Insert or update by (normalised question, scope). The apply pipeline calls
/// this when the user answers a popup, so re-answering the same question has
/// to overwrite rather than fail on the unique index.
pub async fn upsert(
    pool: &SqlitePool,
    q: &NewTemplateQuestion,
) -> Result<TemplateQuestion> {
    let ts = now();
    Ok(sqlx::query_as::<_, TemplateQuestion>(
        "INSERT INTO template_question
           (key, question_text, answer, field_type, site_scope, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (key, COALESCE(site_scope, '')) DO UPDATE SET
           question_text = excluded.question_text,
           answer        = excluded.answer,
           field_type    = excluded.field_type,
           updated_at    = excluded.updated_at
         RETURNING *",
    )
    .bind(question_key(&q.question_text))
    .bind(&q.question_text)
    .bind(&q.answer)
    .bind(&q.field_type)
    .bind(&q.site_scope)
    .bind(&ts)
    .bind(&ts)
    .fetch_one(pool)
    .await?)
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM template_question WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}
