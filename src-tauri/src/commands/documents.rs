use crate::error::Result;
use crate::store::documents;
use crate::store::models::Document;
use crate::AppState;
use tauri::State;

#[tauri::command]
pub async fn documents_list(state: State<'_, AppState>) -> Result<Vec<Document>> {
    documents::list(state.db.pool()).await
}

#[tauri::command]
pub async fn documents_add(
    label: String,
    path: String,
    state: State<'_, AppState>,
) -> Result<Document> {
    documents::add(state.db.pool(), label.trim(), &path).await
}

#[tauri::command]
pub async fn documents_set_default_resume(id: i64, state: State<'_, AppState>) -> Result<()> {
    documents::set_default_resume(state.db.pool(), id).await
}

#[tauri::command]
pub async fn documents_delete(id: i64, state: State<'_, AppState>) -> Result<()> {
    documents::delete(state.db.pool(), id).await
}
