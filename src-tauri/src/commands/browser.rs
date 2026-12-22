//! Thin Tauri command wrappers. All real behaviour lives in `browser` and,
//! from Phase 2 on, in `pipeline`.

use crate::browser::{BrowserStatus, TabInfo};
use crate::error::Result;
use crate::AppState;
use std::path::PathBuf;
use tauri::State;

#[tauri::command]
pub async fn browser_launch(state: State<'_, AppState>) -> Result<BrowserStatus> {
    state.browser.launch().await
}

#[tauri::command]
pub async fn browser_status(state: State<'_, AppState>) -> Result<BrowserStatus> {
    state.browser.status().await
}

#[tauri::command]
pub async fn browser_shutdown(state: State<'_, AppState>) -> Result<()> {
    state.browser.shutdown().await
}

#[tauri::command]
pub async fn browser_set_path(path: Option<String>, state: State<'_, AppState>) -> Result<()> {
    state.browser.set_browser_override(path.map(PathBuf::from)).await;
    Ok(())
}

/// Hand off to an un-automated window for a manual sign-in. Needed wherever
/// the site uses Google (JobStreet/SEEK, Indeed), which refuses to sign in
/// to a browser that reports `navigator.webdriver`.
#[tauri::command]
pub async fn browser_begin_sign_in(url: String, state: State<'_, AppState>) -> Result<()> {
    state.browser.begin_sign_in(&url).await
}

#[tauri::command]
pub async fn browser_finish_sign_in(state: State<'_, AppState>) -> Result<BrowserStatus> {
    state.browser.finish_sign_in().await
}

#[tauri::command]
pub async fn browser_sign_in_pending(state: State<'_, AppState>) -> Result<bool> {
    Ok(state.browser.sign_in_pending().await)
}

#[tauri::command]
pub async fn tabs_list(state: State<'_, AppState>) -> Result<Vec<TabInfo>> {
    state.browser.list_tabs().await
}

#[tauri::command]
pub async fn tab_open(url: String, state: State<'_, AppState>) -> Result<TabInfo> {
    state.browser.open_tab(&url).await
}

#[tauri::command]
pub async fn tab_activate(id: String, state: State<'_, AppState>) -> Result<()> {
    state.browser.activate_tab(&id).await
}
