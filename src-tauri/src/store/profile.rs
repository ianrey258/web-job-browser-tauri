use crate::error::Result;
use crate::store::db::now;
use crate::store::models::{NewProfileSource, Profile, ProfileSource};
use sqlx::SqlitePool;

pub async fn active(pool: &SqlitePool) -> Result<Option<Profile>> {
    Ok(
        sqlx::query_as::<_, Profile>("SELECT * FROM profile WHERE is_active = 1")
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<Profile>> {
    Ok(
        sqlx::query_as::<_, Profile>("SELECT * FROM profile ORDER BY created_at")
            .fetch_all(pool)
            .await?,
    )
}

/// Creates a profile and makes it active. The first profile has to become
/// active or the rest of the app has nothing to work from.
pub async fn create(pool: &SqlitePool, name: &str) -> Result<Profile> {
    let mut tx = pool.begin().await?;
    let ts = now();

    sqlx::query("UPDATE profile SET is_active = 0, updated_at = ? WHERE is_active = 1")
        .bind(&ts)
        .execute(&mut *tx)
        .await?;

    let profile = sqlx::query_as::<_, Profile>(
        "INSERT INTO profile (name, is_active, created_at, updated_at)
         VALUES (?, 1, ?, ?) RETURNING *",
    )
    .bind(name)
    .bind(&ts)
    .bind(&ts)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(profile)
}

pub async fn set_active(pool: &SqlitePool, id: i64) -> Result<()> {
    let mut tx = pool.begin().await?;
    let ts = now();

    // Clearing first keeps the partial unique index on is_active satisfied
    // at every point in the transaction.
    sqlx::query("UPDATE profile SET is_active = 0, updated_at = ? WHERE is_active = 1")
        .bind(&ts)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE profile SET is_active = 1, updated_at = ? WHERE id = ?")
        .bind(&ts)
        .bind(id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM profile WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn sources(pool: &SqlitePool, profile_id: i64) -> Result<Vec<ProfileSource>> {
    Ok(sqlx::query_as::<_, ProfileSource>(
        "SELECT * FROM profile_source WHERE profile_id = ? ORDER BY created_at",
    )
    .bind(profile_id)
    .fetch_all(pool)
    .await?)
}

pub async fn add_source(
    pool: &SqlitePool,
    profile_id: i64,
    src: &NewProfileSource,
) -> Result<ProfileSource> {
    let ts = now();
    // Pasted text is already extracted; a URL or file is extracted later, so
    // only stamp extracted_at when there is actually text.
    let extracted_at = src.extracted_text.as_ref().map(|_| ts.clone());

    Ok(sqlx::query_as::<_, ProfileSource>(
        "INSERT INTO profile_source
           (profile_id, kind, label, location, extracted_text, extracted_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(profile_id)
    .bind(&src.kind)
    .bind(&src.label)
    .bind(&src.location)
    .bind(&src.extracted_text)
    .bind(extracted_at)
    .bind(&ts)
    .fetch_one(pool)
    .await?)
}

pub async fn delete_source(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM profile_source WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}
