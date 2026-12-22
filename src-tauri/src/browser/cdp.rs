//! Owns the live CDP connection and the mapping between cockpit tabs and
//! browser targets.

use crate::browser::launcher::{self, BrowserBinary};
use crate::error::{AppError, Result};
use chromiumoxide::browser::Browser;
use chromiumoxide::Page;
use futures::StreamExt;
use std::path::PathBuf;
use tokio::process::Child;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, serde::Serialize)]
pub struct BrowserStatus {
    pub running: bool,
    pub binary_path: Option<String>,
    pub product: Option<String>,
    pub protocol_version: Option<String>,
    pub user_agent: Option<String>,
    pub ws_url: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TabInfo {
    pub id: String,
    pub url: String,
    pub title: String,
}

struct Session {
    browser: Browser,
    /// Kept so the browser is killed when the session is dropped
    /// (`kill_on_drop` is set at spawn).
    _child: Child,
    /// Drives the CDP event loop; aborted on shutdown.
    handler: JoinHandle<()>,
    binary: BrowserBinary,
    ws_url: String,
    /// The tab the search pipeline drives, so a long run does not fight the
    /// user for whichever tab happens to be focused.
    work_tab: Option<String>,
    product: String,
    protocol_version: String,
    user_agent: String,
}

/// Fallback wait for a client-rendered page; adapters override it via
/// `SiteAdapter::ready_timeout_ms`.
const READY_TIMEOUT_MS: u64 = 15_000;
const READY_POLL_MS: u64 = 250;
/// Settle time when the caller named no readiness selector.
const SETTLE_MS: u64 = 700;

pub struct BrowserManager {
    session: Mutex<Option<Session>>,
    user_data_dir: PathBuf,
    browser_override: Mutex<Option<PathBuf>>,
    /// The un-automated window opened for a manual sign-in, if one is open.
    sign_in: Mutex<Option<Child>>,
}

impl BrowserManager {
    pub fn new(user_data_dir: PathBuf) -> Self {
        Self {
            session: Mutex::new(None),
            user_data_dir,
            browser_override: Mutex::new(None),
            sign_in: Mutex::new(None),
        }
    }

    pub async fn set_browser_override(&self, path: Option<PathBuf>) {
        *self.browser_override.lock().await = path;
    }

    pub async fn launch(&self) -> Result<BrowserStatus> {
        let mut guard = self.session.lock().await;
        if guard.is_some() {
            drop(guard);
            return self.status().await;
        }

        // A sign-in window holds the same profile directory, and Chrome
        // locks a profile exclusively. Launching anyway produces a browser
        // that exits on startup and a timeout that explains nothing, so say
        // what is actually in the way. The window is not closed for them:
        // they may be halfway through typing a password into it.
        if self.sign_in.lock().await.is_some() {
            return Err(AppError::Other(
                "The sign-in window is still open, and it is using the same \
                 browser profile. Finish signing in and press “I'm signed in”, \
                 or close that window first."
                    .into(),
            ));
        }

        let override_path = self.browser_override.lock().await.clone();
        let binary = launcher::discover(override_path.as_deref())?;
        let launched = launcher::launch(binary, &self.user_data_dir).await?;

        let (browser, mut handler) = Browser::connect(&launched.ws_url).await?;

        // chromiumoxide does nothing until this stream is polled: every
        // request and event flows through it, so it must outlive the session.
        let handler_task = tokio::spawn(async move {
            while let Some(event) = handler.next().await {
                if let Err(err) = event {
                    tracing::warn!(?err, "cdp handler error");
                }
            }
            tracing::info!("cdp handler loop ended");
        });

        let version = browser.version().await?;

        let session = Session {
            browser,
            _child: launched.child,
            handler: handler_task,
            binary: launched.binary,
            ws_url: launched.ws_url,
            work_tab: None,
            product: version.product,
            protocol_version: version.protocol_version,
            user_agent: version.user_agent,
        };
        *guard = Some(session);
        drop(guard);

        self.status().await
    }

    pub async fn status(&self) -> Result<BrowserStatus> {
        let guard = self.session.lock().await;
        Ok(match guard.as_ref() {
            None => BrowserStatus {
                running: false,
                binary_path: None,
                product: None,
                protocol_version: None,
                user_agent: None,
                ws_url: None,
            },
            Some(s) => BrowserStatus {
                running: true,
                binary_path: Some(s.binary.path.display().to_string()),
                product: Some(s.product.clone()),
                protocol_version: Some(s.protocol_version.clone()),
                user_agent: Some(s.user_agent.clone()),
                ws_url: Some(s.ws_url.clone()),
            },
        })
    }

    pub async fn shutdown(&self) -> Result<()> {
        let mut guard = self.session.lock().await;
        if let Some(mut session) = guard.take() {
            // Ask politely first so the profile directory is flushed cleanly;
            // the child is killed on drop regardless.
            if let Err(err) = session.browser.close().await {
                tracing::warn!(?err, "browser close failed; falling back to kill");
            }
            session.handler.abort();
        }
        Ok(())
    }

    pub async fn open_tab(&self, url: &str) -> Result<TabInfo> {
        let guard = self.session.lock().await;
        let session = guard.as_ref().ok_or(AppError::BrowserNotRunning)?;
        let page = session.browser.new_page(url).await?;
        describe(&page).await
    }

    pub async fn list_tabs(&self) -> Result<Vec<TabInfo>> {
        let guard = self.session.lock().await;
        let session = guard.as_ref().ok_or(AppError::BrowserNotRunning)?;
        let pages = session.browser.pages().await?;

        let mut out = Vec::with_capacity(pages.len());
        for page in pages {
            out.push(describe(&page).await?);
        }
        Ok(out)
    }

    /// Bring a tab to the front in the browser window. The cockpit's tab strip
    /// mirrors browser targets rather than owning them, so switching tabs in
    /// the app and in the browser stay in sync.
    pub async fn activate_tab(&self, id: &str) -> Result<()> {
        let guard = self.session.lock().await;
        let session = guard.as_ref().ok_or(AppError::BrowserNotRunning)?;

        let pages = session.browser.pages().await?;
        let page = pages
            .into_iter()
            .find(|p| p.target_id().inner().as_str() == id)
            .ok_or_else(|| AppError::UnknownTab(id.to_string()))?;

        page.activate().await?;
        Ok(())
    }
}

impl BrowserManager {
    /// Open a plain, un-automated window at `url` so the user can sign in —
    /// including through Google, which rejects any browser reporting
    /// `navigator.webdriver`. The CDP instance is stopped first because
    /// Chrome locks the profile directory, and the session cookies written
    /// here are picked up when it restarts.
    pub async fn begin_sign_in(&self, url: &str) -> Result<()> {
        let mut pending = self.sign_in.lock().await;
        if pending.is_some() {
            return Ok(());
        }

        let override_path = self.browser_override.lock().await.clone();
        let binary = launcher::discover(override_path.as_deref())?;

        self.shutdown().await?;
        // Chrome releases the profile lock asynchronously; reconnecting
        // immediately can race it.
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;

        *pending = Some(launcher::launch_plain(&binary, &self.user_data_dir, url).await?);
        Ok(())
    }

    /// Close the sign-in window and reattach over CDP.
    pub async fn finish_sign_in(&self) -> Result<BrowserStatus> {
        {
            let mut pending = self.sign_in.lock().await;
            if let Some(mut child) = pending.take() {
                // The user is told to close the window themselves; killing is
                // the fallback when they just click the button instead.
                let _ = child.kill().await;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        self.launch().await
    }

    pub async fn sign_in_pending(&self) -> bool {
        self.sign_in.lock().await.is_some()
    }

    /// Navigate the pipeline's tab and return the *rendered* DOM — not the
    /// raw HTTP body, so anything the page builds with JavaScript is already
    /// in place by the time the adapter parses it.
    pub async fn load_html(&self, url: &str) -> Result<String> {
        self.load_html_when(url, None, READY_TIMEOUT_MS).await
    }

    /// As `load_html`, but waits for `ready` to appear first.
    ///
    /// `wait_for_navigation` resolves on the document load event, which on a
    /// client-rendered site (JobStreet, Indeed) fires long before any job
    /// card exists. Without this an adapter parses an empty shell and the
    /// run looks like "no results" rather than "too early".
    pub async fn load_html_when(
        &self,
        url: &str,
        ready: Option<&str>,
        timeout_ms: u64,
    ) -> Result<String> {
        let page = self.work_page().await?;
        page.goto(url).await?;
        page.wait_for_navigation().await?;

        match ready {
            Some(selector) => {
                let js = format!(
                    "!!document.querySelector({})",
                    serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".into())
                );
                let deadline =
                    tokio::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
                loop {
                    let found = page
                        .evaluate(js.as_str())
                        .await
                        .ok()
                        .and_then(|r| r.into_value::<bool>().ok())
                        .unwrap_or(false);
                    if found {
                        break;
                    }
                    if tokio::time::Instant::now() >= deadline {
                        // Returning the DOM anyway lets the caller report
                        // "parsed 0 cards" with the real page in hand, which
                        // is more useful than a bare timeout error.
                        tracing::warn!(%url, selector, "ready selector never appeared");
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(READY_POLL_MS)).await;
                }
            }
            None => {
                tokio::time::sleep(std::time::Duration::from_millis(SETTLE_MS)).await;
            }
        }

        Ok(page.content().await?)
    }

    /// Run a boolean JavaScript expression in the pipeline's tab. Used for
    /// the per-site "am I signed in?" probe.
    pub async fn probe_bool(&self, js: &str) -> Result<bool> {
        let page = self.work_page().await?;
        let result = page.evaluate(js).await?;
        Ok(result.into_value::<bool>().unwrap_or(false))
    }

    /// Read a tab's DOM **without navigating to it**.
    ///
    /// For sites that block automated navigation, the user drives the browser
    /// to the page themselves and the app only reads what is already there —
    /// no `Page.navigate`, nothing for the site to react to beyond an
    /// ordinary DOM read.
    ///
    /// With no `tab_id`, picks the tab the user is actually looking at:
    /// `document.visibilityState` is "visible" only for the foreground tab of
    /// a window.
    pub async fn current_html(&self, tab_id: Option<&str>) -> Result<(String, String)> {
        let guard = self.session.lock().await;
        let session = guard.as_ref().ok_or(AppError::BrowserNotRunning)?;
        let pages = session.browser.pages().await?;

        let page = match tab_id {
            Some(id) => pages
                .into_iter()
                .find(|p| p.target_id().inner().as_str() == id)
                .ok_or_else(|| AppError::UnknownTab(id.to_string()))?,
            None => {
                let mut visible = None;
                for page in pages {
                    let is_visible = page
                        .evaluate("document.visibilityState === 'visible'")
                        .await
                        .ok()
                        .and_then(|r| r.into_value::<bool>().ok())
                        .unwrap_or(false);
                    // Keep the last page as a fallback so a browser with no
                    // reported-visible tab still yields something.
                    if is_visible {
                        visible = Some(page);
                        break;
                    }
                    visible.get_or_insert(page);
                }
                visible.ok_or(AppError::BrowserNotRunning)?
            }
        };

        let url = page.url().await?.unwrap_or_default();
        Ok((page.content().await?, url))
    }

    /// Bring the browser window forward so the user can act in it — used
    /// when a run needs a manual login.
    pub async fn focus_work_tab(&self) -> Result<()> {
        let page = self.work_page().await?;
        page.activate().await?;
        page.bring_to_front().await?;
        Ok(())
    }

    /// The pipeline's own tab, recreated if the user closed it.
    async fn work_page(&self) -> Result<Page> {
        let mut guard = self.session.lock().await;
        let session = guard.as_mut().ok_or(AppError::BrowserNotRunning)?;

        if let Some(id) = session.work_tab.clone() {
            let pages = session.browser.pages().await?;
            if let Some(page) = pages.into_iter().find(|p| p.target_id().inner().as_str() == id) {
                return Ok(page);
            }
        }

        let page = session.browser.new_page("about:blank").await?;
        session.work_tab = Some(page.target_id().inner().clone());
        Ok(page)
    }
}

async fn describe(page: &Page) -> Result<TabInfo> {
    Ok(TabInfo {
        id: page.target_id().inner().clone(),
        url: page.url().await?.unwrap_or_default(),
        title: page.get_title().await?.unwrap_or_default(),
    })
}
