use crate::ai::{
    anthropic::AnthropicClient, claude_code::ClaudeCodeClient, openai::OpenAiClient, AiClient,
    ConnectionCheck, Provider,
    DEFAULT_ANTHROPIC_MODEL, DEFAULT_OPENAI_BASE_URL,
};
use crate::error::{AppError, Result};
use crate::store::settings;
use crate::{secrets, AppState};
use serde::Serialize;
use sqlx::SqlitePool;
use tauri::State;

pub const KEY_PROVIDER: &str = "provider";
pub const KEY_MODEL: &str = "model";
pub const KEY_OPENAI_MODEL: &str = "openai_model";
pub const KEY_OPENAI_BASE_URL: &str = "openai_base_url";
pub const KEY_BROWSER_PATH: &str = "browser_path";
pub const KEY_CLAUDE_CODE_MODEL: &str = "claude_code_model";
pub const KEY_CLAUDE_CODE_PATH: &str = "claude_code_path";

#[derive(Debug, Serialize)]
pub struct SettingsView {
    pub provider: String,
    pub model: String,
    pub openai_model: String,
    pub openai_base_url: String,
    pub browser_path: Option<String>,
    /// Whether a key exists for each provider — never the key itself.
    pub anthropic_key_set: bool,
    pub openai_key_set: bool,
    pub keychain_available: bool,
    pub claude_code_model: String,
    /// Empty when the app should find the CLI itself.
    pub claude_code_path: String,
    /// Where the app found `claude`, or None when it could not.
    pub claude_code_found: Option<String>,
}

async fn provider_of(pool: &SqlitePool) -> Result<Provider> {
    Ok(settings::get(pool, KEY_PROVIDER)
        .await?
        .map(|s| Provider::parse(&s))
        .unwrap_or(Provider::Anthropic))
}

/// The model string for whichever provider is selected. They are stored
/// separately so switching back and forth does not lose either one.
async fn model_of(pool: &SqlitePool, provider: Provider) -> Result<String> {
    Ok(match provider {
        Provider::Anthropic => settings::get(pool, KEY_MODEL)
            .await?
            .unwrap_or_else(|| DEFAULT_ANTHROPIC_MODEL.to_string()),
        Provider::OpenAi => settings::get(pool, KEY_OPENAI_MODEL).await?.unwrap_or_default(),
        Provider::ClaudeCode => settings::get(pool, KEY_CLAUDE_CODE_MODEL)
            .await?
            .unwrap_or_else(|| DEFAULT_ANTHROPIC_MODEL.to_string()),
    })
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Result<SettingsView> {
    let pool = state.db.pool();
    let keychain_available = secrets::store_available();

    Ok(SettingsView {
        provider: provider_of(pool).await?.as_str().to_string(),
        model: settings::get(pool, KEY_MODEL)
            .await?
            .unwrap_or_else(|| DEFAULT_ANTHROPIC_MODEL.to_string()),
        openai_model: settings::get(pool, KEY_OPENAI_MODEL).await?.unwrap_or_default(),
        claude_code_model: settings::get(pool, KEY_CLAUDE_CODE_MODEL)
            .await?
            .unwrap_or_else(|| DEFAULT_ANTHROPIC_MODEL.to_string()),
        claude_code_path: settings::get(pool, KEY_CLAUDE_CODE_PATH).await?.unwrap_or_default(),
        claude_code_found: crate::ai::claude_code::discover()
            .map(|p| p.display().to_string()),
        openai_base_url: settings::get(pool, KEY_OPENAI_BASE_URL)
            .await?
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| DEFAULT_OPENAI_BASE_URL.to_string()),
        browser_path: settings::get(pool, KEY_BROWSER_PATH).await?,
        // Probing the keychain when there is none produces a confusing error,
        // so report "not set" rather than failing the whole settings load.
        anthropic_key_set: keychain_available
            && secrets::get_api_key(Provider::Anthropic)?.is_some(),
        openai_key_set: keychain_available && secrets::get_api_key(Provider::OpenAi)?.is_some(),
        keychain_available,
    })
}

#[tauri::command]
pub async fn settings_set_provider(provider: String, state: State<'_, AppState>) -> Result<()> {
    settings::set(
        state.db.pool(),
        KEY_PROVIDER,
        Provider::parse(&provider).as_str(),
    )
    .await
}

#[tauri::command]
pub async fn settings_set_model(
    provider: String,
    model: String,
    state: State<'_, AppState>,
) -> Result<()> {
    let key = match Provider::parse(&provider) {
        Provider::Anthropic => KEY_MODEL,
        Provider::OpenAi => KEY_OPENAI_MODEL,
        Provider::ClaudeCode => KEY_CLAUDE_CODE_MODEL,
    };
    settings::set(state.db.pool(), key, model.trim()).await
}

/// Where the `claude` binary is. Empty means "find it".
#[tauri::command]
pub async fn settings_set_claude_code_path(
    path: String,
    state: State<'_, AppState>,
) -> Result<()> {
    settings::set(state.db.pool(), KEY_CLAUDE_CODE_PATH, path.trim()).await
}

#[tauri::command]
pub async fn settings_set_openai_base_url(
    url: String,
    state: State<'_, AppState>,
) -> Result<()> {
    let url = url.trim();
    // Empty means "use the default", which settings_get resolves on read.
    settings::set(state.db.pool(), KEY_OPENAI_BASE_URL, url).await
}

#[tauri::command]
pub async fn settings_set_browser_path(
    path: Option<String>,
    state: State<'_, AppState>,
) -> Result<()> {
    settings::set(
        state.db.pool(),
        KEY_BROWSER_PATH,
        path.as_deref().unwrap_or(""),
    )
    .await?;
    // Keep the live browser manager in step so the next launch uses it
    // without an app restart.
    state
        .browser
        .set_browser_override(path.filter(|p| !p.is_empty()).map(Into::into))
        .await;
    Ok(())
}

#[tauri::command]
pub async fn settings_set_api_key(provider: String, key: String) -> Result<()> {
    let provider = Provider::parse(&provider);
    if key.trim().is_empty() {
        return secrets::clear_api_key(provider);
    }
    secrets::set_api_key(provider, key.trim())
}

#[tauri::command]
pub async fn settings_clear_api_key(provider: String) -> Result<()> {
    secrets::clear_api_key(Provider::parse(&provider))
}

/// Build the configured provider's client plus the model to use with it.
pub async fn ai_client(state: &State<'_, AppState>) -> Result<(AiClient, String)> {
    let pool = state.db.pool();
    let provider = provider_of(pool).await?;
    let model = model_of(pool, provider).await?;
    if model.trim().is_empty() {
        return Err(AppError::Other(
            "No model is set. Pick one in Settings — run Test connection to list what your key can use.".into(),
        ));
    }
    Ok((build_client(state, provider).await?, model))
}

/// Construct the selected provider's client.
///
/// The API key is fetched per provider rather than up front: Claude Code
/// has none to fetch, since it authenticates itself.
async fn build_client(state: &State<'_, AppState>, provider: Provider) -> Result<AiClient> {
    let pool = state.db.pool();
    Ok(match provider {
        Provider::Anthropic => {
            let key = secrets::get_api_key(provider)?.ok_or(AppError::NoApiKey)?;
            AiClient::Anthropic(AnthropicClient::new(key))
        }
        Provider::OpenAi => {
            let key = secrets::get_api_key(provider)?.ok_or(AppError::NoApiKey)?;
            let base = settings::get(pool, KEY_OPENAI_BASE_URL)
                .await?
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| DEFAULT_OPENAI_BASE_URL.to_string());
            AiClient::OpenAi(OpenAiClient::new(key, &base))
        }
        Provider::ClaudeCode => {
            let configured = settings::get(pool, KEY_CLAUDE_CODE_PATH).await?;
            AiClient::ClaudeCode(ClaudeCodeClient::new(
                configured.as_deref(),
                state.scratch_dir.clone(),
            )?)
        }
    })
}

#[tauri::command]
pub async fn settings_test_connection(state: State<'_, AppState>) -> Result<ConnectionCheck> {
    // Not ai_client(): the whole point of the test is to work before a model
    // has been chosen, so an empty model must not be an error here.
    let pool = state.db.pool();
    let provider = provider_of(pool).await?;
    let model = model_of(pool, provider).await?;
    let client = build_client(&state, provider).await?;

    client.test_connection(&model).await
}
