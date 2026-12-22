//! API key storage. Keys go to the OS keychain (Windows Credential Manager /
//! macOS Keychain / Secret Service), never to the database or a config file,
//! so copying the app's data directory leaks nothing.
//!
//! Each provider gets its own entry, so switching provider does not discard
//! the other one's key.

use crate::ai::Provider;
use crate::error::Result;
use keyring::Entry;

const SERVICE: &str = "com.ianrey258.webjobbrowser";

fn account(provider: Provider) -> &'static str {
    match provider {
        Provider::Anthropic => "anthropic-api-key",
        Provider::OpenAi => "openai-api-key",
        // Never read or written: Claude Code signs in on its own, which is
        // the reason to use it. The entry exists only so the match is total.
        Provider::ClaudeCode => "claude-code-unused",
    }
}

/// Whether a platform credential store is actually usable. On a headless
/// Linux box (or WSL without a keyring daemon) there is no Secret Service,
/// and every call below will fail; the Settings panel checks this first so it
/// can say why instead of showing an opaque error per keystroke.
pub fn store_available() -> bool {
    Entry::store_status().is_ok()
}

pub fn set_api_key(provider: Provider, key: &str) -> Result<()> {
    Entry::new(SERVICE, account(provider))?.set_password(key)?;
    Ok(())
}

pub fn get_api_key(provider: Provider) -> Result<Option<String>> {
    match Entry::new(SERVICE, account(provider))?.get_password() {
        Ok(key) => Ok(Some(key)),
        // "Never set" is a normal first-run state, not a failure.
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

pub fn clear_api_key(provider: Provider) -> Result<()> {
    match Entry::new(SERVICE, account(provider))?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(err.into()),
    }
}
