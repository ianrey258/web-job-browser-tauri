use serde::{Serialize, Serializer};

pub type Result<T> = std::result::Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("no Chromium-based browser found. Install Google Chrome, or set a browser path in Settings.")]
    NoBrowserFound,

    #[error(
        "the browser did not expose a debugging port within {0:?}. It started \
         and stayed running, so it is either unusually slow or could not open \
         the port; browser-stderr.log in the profile directory may say why."
    )]
    DebugPortTimeout(std::time::Duration),

    #[error("the browser is not running. Launch it first.")]
    BrowserNotRunning,

    #[error("no tab with id {0}")]
    UnknownTab(String),

    #[error("no Claude API key is set. Add one in Settings.")]
    NoApiKey,

    #[error("no profile yet. Create one in the Portfolio panel first.")]
    NoActiveProfile,

    #[error("Claude API returned {status}: {message}")]
    Api { status: u16, message: String },

    #[error("browser protocol error: {0}")]
    Cdp(#[from] chromiumoxide::error::CdpError),

    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),

    #[error("database migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),

    #[error("keychain error: {0}")]
    Keyring(#[from] keyring::Error),

    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

// Tauri requires command errors to be serializable. Serialising as the
// Display string keeps the operator-facing wording from the variants above
// as the single source of truth, instead of restating it in the frontend.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}
