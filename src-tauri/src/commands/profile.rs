use crate::error::{AppError, Result};
use crate::store::models::{NewProfileSource, Profile, ProfileSource};
use crate::store::profile;
use crate::AppState;
use tauri::State;

#[tauri::command]
pub async fn profile_list(state: State<'_, AppState>) -> Result<Vec<Profile>> {
    profile::list(state.db.pool()).await
}

#[tauri::command]
pub async fn profile_active(state: State<'_, AppState>) -> Result<Option<Profile>> {
    profile::active(state.db.pool()).await
}

#[tauri::command]
pub async fn profile_create(name: String, state: State<'_, AppState>) -> Result<Profile> {
    profile::create(state.db.pool(), name.trim()).await
}

#[tauri::command]
pub async fn profile_set_active(id: i64, state: State<'_, AppState>) -> Result<()> {
    profile::set_active(state.db.pool(), id).await
}

#[tauri::command]
pub async fn profile_delete(id: i64, state: State<'_, AppState>) -> Result<()> {
    profile::delete(state.db.pool(), id).await
}

#[tauri::command]
pub async fn profile_sources(state: State<'_, AppState>) -> Result<Vec<ProfileSource>> {
    let pool = state.db.pool();
    let active = profile::active(pool).await?.ok_or(AppError::NoActiveProfile)?;
    profile::sources(pool, active.id).await
}

#[tauri::command]
pub async fn profile_add_source(
    source: NewProfileSource,
    state: State<'_, AppState>,
) -> Result<ProfileSource> {
    let pool = state.db.pool();
    let active = profile::active(pool).await?.ok_or(AppError::NoActiveProfile)?;
    profile::add_source(pool, active.id, &source).await
}

#[tauri::command]
pub async fn profile_delete_source(id: i64, state: State<'_, AppState>) -> Result<()> {
    profile::delete_source(state.db.pool(), id).await
}
