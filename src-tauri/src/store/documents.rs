use crate::error::Result;
use crate::store::db::now;
use crate::store::models::Document;
use sqlx::SqlitePool;
use std::path::Path;

pub async fn list(pool: &SqlitePool) -> Result<Vec<Document>> {
    Ok(
        sqlx::query_as::<_, Document>("SELECT * FROM document ORDER BY created_at")
            .fetch_all(pool)
            .await?,
    )
}

pub async fn add(pool: &SqlitePool, label: &str, path: &str) -> Result<Document> {
    let p = Path::new(path);
    let size = tokio::fs::metadata(p).await.ok().map(|m| m.len() as i64);
    let mime = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|ext| match ext.to_ascii_lowercase().as_str() {
            "pdf" => "application/pdf",
            "md" => "text/markdown",
            "txt" => "text/plain",
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            _ => "application/octet-stream",
        })
        .map(str::to_string);

    Ok(sqlx::query_as::<_, Document>(
        "INSERT INTO document (label, path, mime, size_bytes, created_at)
         VALUES (?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(label)
    .bind(path)
    .bind(mime)
    .bind(size)
    .bind(now())
    .fetch_one(pool)
    .await?)
}

/// Exactly one document is the résumé attached by default.
pub async fn set_default_resume(pool: &SqlitePool, id: i64) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE document SET is_default_resume = 0 WHERE is_default_resume = 1")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE document SET is_default_resume = 1 WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM document WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}
