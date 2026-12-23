mod ai;
mod browser;
mod commands;
mod error;
mod pipeline;
mod ratelimit;
mod secrets;
mod sites;
mod store;

use browser::BrowserManager;
use store::Db;
use tauri::{Manager, RunEvent};

pub struct AppState {
    pub browser: BrowserManager,
    pub db: Db,
    /// Where captured page HTML is written, for writing and repairing
    /// site adapters.
    pub capture_dir: std::path::PathBuf,
    /// An empty directory the Claude Code CLI is run in, so the agent's view
    /// of the filesystem holds none of the user's files.
    pub scratch_dir: std::path::PathBuf,
}

/// Set as soon as the path is known, so a crash can still say where it wrote
/// the details.
static DATA_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Only the first crash opens a dialog. A panicking loop should not bury the
/// screen in them.
static DIALOG_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A release build on Windows is linked without a console, so a panic prints
/// to a stderr that goes nowhere and the process simply vanishes -- which is
/// indistinguishable from the app never launching. This writes the reason
/// somewhere it can be read, and shows it.
///
/// Startup is the case that needs this most: Tauri runs the setup hook inside
/// the event loop and panics if it fails, so it happens before there is a
/// window to report it in.
fn report_crash(err: &dyn std::fmt::Display) {
    tracing::error!(%err, "fatal");

    let mut wrote = String::new();
    if let Some(dir) = DATA_DIR.get() {
        let path = dir.join("crash.log");
        let body = format!("{}\n{err}\n", store::db::now());
        if std::fs::create_dir_all(dir).is_ok() && std::fs::write(&path, body).is_ok() {
            wrote = format!("\n\nWritten to:\n{}", path.display());
        }
    }

    // A dialog needs something to draw on, and only the first one is useful.
    let headless = cfg!(unix)
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none();
    if !headless && !DIALOG_SHOWN.swap(true, std::sync::atomic::Ordering::SeqCst) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("AI Job Browser could not start")
            .set_description(format!("{err}{wrote}"))
            .show();
    }
}

/// Reports panics through [`report_crash`] before handing them to the default
/// hook, which still writes the backtrace for anyone running from a terminal.
fn install_crash_reporter() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panicked with no message".to_owned());
        report_crash(&payload);
        previous(info);
    }));
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,app_lib=debug".into()),
        )
        .init();

    install_crash_reporter();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_local_data_dir()?;
            let _ = DATA_DIR.set(data_dir.clone());

            // The browser profile lives under the app's own data directory so
            // the user's personal Chrome profile is never touched, and so the
            // job-site logins survive restarts.
            let profile_dir = data_dir.join("profiles").join("default");
            let db_path = data_dir.join("app.db");
            let capture_dir = data_dir.join("captures");
            let scratch_dir = data_dir.join("scratch");

            let state = tauri::async_runtime::block_on(async move {
                let db = Db::open(&db_path).await?;

                let browser = BrowserManager::new(profile_dir);
                // Re-apply the saved browser override so a configured path
                // survives a restart without the user re-picking it.
                if let Some(path) =
                    store::settings::get(db.pool(), commands::settings::KEY_BROWSER_PATH)
                        .await?
                        .filter(|p| !p.is_empty())
                {
                    browser.set_browser_override(Some(path.into())).await;
                }

                Ok::<_, error::AppError>(AppState { browser, db, capture_dir, scratch_dir })
            })?;

            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::browser::browser_launch,
            commands::browser::browser_status,
            commands::browser::browser_shutdown,
            commands::browser::browser_set_path,
            commands::browser::browser_begin_sign_in,
            commands::browser::browser_finish_sign_in,
            commands::browser::browser_sign_in_pending,
            commands::browser::tabs_list,
            commands::browser::tab_open,
            commands::browser::tab_activate,
            commands::settings::settings_get,
            commands::settings::settings_set_provider,
            commands::settings::settings_set_model,
            commands::settings::settings_set_claude_code_path,
            commands::settings::settings_set_openai_base_url,
            commands::settings::settings_set_browser_path,
            commands::settings::settings_set_api_key,
            commands::settings::settings_clear_api_key,
            commands::settings::settings_test_connection,
            commands::profile::profile_list,
            commands::profile::profile_active,
            commands::profile::profile_create,
            commands::profile::profile_set_active,
            commands::profile::profile_delete,
            commands::profile::profile_sources,
            commands::profile::profile_add_source,
            commands::profile::profile_delete_source,
            commands::questions::questions_list,
            commands::questions::questions_upsert,
            commands::questions::questions_delete,
            commands::documents::documents_list,
            commands::documents::documents_add,
            commands::documents::documents_set_default_resume,
            commands::documents::documents_delete,
            commands::jobs::sites_list,
            commands::jobs::jobs_find,
            commands::jobs::jobs_list,
            commands::jobs::jobs_count,
            commands::jobs::sites_capture,
            commands::jobs::sites_capture_current,
            commands::jobs::selectors_diagnose,
            commands::jobs::selectors_apply,
            commands::jobs::selectors_revert,
            commands::jobs::selectors_list,
            commands::jobs::activity_recent,
            commands::jobs::activity_clear,
            commands::jobs::job_detail,
            commands::jobs::jobs_rank,
            commands::jobs::jobs_ranked,
            commands::jobs::ai_spend,
            commands::jobs::jobs_open,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(err) => {
            report_crash(&err);
            std::process::exit(1);
        }
    };

    app.run(|handle, event| {
        // Without this the spawned browser outlives the cockpit and keeps a
        // lock on the profile directory, so the next launch cannot attach.
        if let RunEvent::ExitRequested { .. } | RunEvent::Exit = event {
            let state = handle.state::<AppState>();
            tauri::async_runtime::block_on(async {
                if let Err(err) = state.browser.shutdown().await {
                    tracing::warn!(?err, "browser shutdown on exit failed");
                }
            });
        }
    });
}
