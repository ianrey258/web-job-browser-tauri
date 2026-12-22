use crate::error::Result;
use crate::store::models::{NewTemplateQuestion, TemplateQuestion};
use crate::store::questions;
use crate::AppState;
use tauri::State;

#[tauri::command]
pub async fn questions_list(state: State<'_, AppState>) -> Result<Vec<TemplateQuestion>> {
    questions::list(state.db.pool()).await
}

#[tauri::command]
pub async fn questions_upsert(
    question: NewTemplateQuestion,
    state: State<'_, AppState>,
) -> Result<TemplateQuestion> {
    questions::upsert(state.db.pool(), &question).await
}

#[tauri::command]
pub async fn questions_delete(id: i64, state: State<'_, AppState>) -> Result<()> {
    questions::delete(state.db.pool(), id).await
}
