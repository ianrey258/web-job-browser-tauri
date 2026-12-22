//! Finding a Chromium-based browser on disk and starting it with a debugging
//! port we can attach to.

use crate::error::{AppError, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::{Child, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Chromium,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BrowserBinary {
    pub path: PathBuf,
    pub kind: BrowserKind,
}

/// How long to wait for the browser to write its DevToolsActivePort file.
const PORT_WAIT: Duration = Duration::from_secs(20);
const PORT_POLL: Duration = Duration::from_millis(100);

/// How much of the browser's own stderr to quote when it fails to start.
const STDERR_TAIL: usize = 1_200;

/// Locate a usable browser, preferring an explicit setting, then Chrome, then
/// Edge (always present on Windows), then a distro Chromium.
pub fn discover(explicit: Option<&Path>) -> Result<BrowserBinary> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(BrowserBinary { path: p.to_path_buf(), kind: classify(p) });
        }
    }
    for (candidate, kind) in candidates() {
        if candidate.is_file() {
            return Ok(BrowserBinary { path: candidate, kind });
        }
    }
    Err(AppError::NoBrowserFound)
}

fn classify(p: &Path) -> BrowserKind {
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if name.contains("msedge") {
        BrowserKind::Edge
    } else if name.contains("chromium") {
        BrowserKind::Chromium
    } else {
        BrowserKind::Chrome
    }
}

#[cfg(target_os = "windows")]
fn candidates() -> Vec<(PathBuf, BrowserKind)> {
    let mut out = Vec::new();
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let pf86 =
        std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();

    for root in [&pf, &pf86, &local] {
        if root.is_empty() {
            continue;
        }
        out.push((
            PathBuf::from(root).join(r"Google\Chrome\Application\chrome.exe"),
            BrowserKind::Chrome,
        ));
    }
    for root in [&pf86, &pf] {
        out.push((
            PathBuf::from(root).join(r"Microsoft\Edge\Application\msedge.exe"),
            BrowserKind::Edge,
        ));
    }
    out
}

#[cfg(target_os = "linux")]
fn candidates() -> Vec<(PathBuf, BrowserKind)> {
    [
        ("google-chrome", BrowserKind::Chrome),
        ("google-chrome-stable", BrowserKind::Chrome),
        ("chromium", BrowserKind::Chromium),
        ("chromium-browser", BrowserKind::Chromium),
        ("microsoft-edge", BrowserKind::Edge),
    ]
    .into_iter()
    .flat_map(|(name, kind)| {
        // Both PATH lookup and the usual absolute locations: a Flatpak-only
        // install will not be on PATH.
        which_on_path(name)
            .into_iter()
            .chain([
                PathBuf::from("/usr/bin").join(name),
                PathBuf::from("/usr/local/bin").join(name),
                PathBuf::from("/opt/google/chrome").join(name),
            ])
            .map(move |p| (p, kind))
    })
    .collect()
}

#[cfg(target_os = "macos")]
fn candidates() -> Vec<(PathBuf, BrowserKind)> {
    vec![
        (
            PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
            BrowserKind::Chrome,
        ),
        (
            PathBuf::from("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
            BrowserKind::Edge,
        ),
        (
            PathBuf::from("/Applications/Chromium.app/Contents/MacOS/Chromium"),
            BrowserKind::Chromium,
        ),
    ]
}

#[cfg(target_os = "linux")]
fn which_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|candidate| candidate.is_file())
}

pub struct LaunchedBrowser {
    pub child: Child,
    pub ws_url: String,
    pub binary: BrowserBinary,
}

/// Start the browser with an ephemeral debugging port and its own profile
/// directory, then read back the port it actually chose.
pub async fn launch(binary: BrowserBinary, user_data_dir: &Path) -> Result<LaunchedBrowser> {
    tokio::fs::create_dir_all(user_data_dir).await?;

    // A stale file from a previous run would otherwise be read as this run's
    // port, and the connection would go to a dead socket.
    let port_file = user_data_dir.join("DevToolsActivePort");
    let _ = tokio::fs::remove_file(&port_file).await;

    // Kept rather than discarded: when the browser refuses to start it says
    // why here, and that sentence is the whole diagnosis. Written to a file
    // instead of a pipe so a chatty browser cannot fill a pipe buffer we are
    // not reading and wedge itself.
    let log_path = stderr_log_path(user_data_dir);
    let stderr =
        std::fs::File::create(&log_path).map(Stdio::from).unwrap_or_else(|_| Stdio::null());

    let mut child = Command::new(&binary.path)
        .arg("--remote-debugging-port=0")
        .arg(format!("--user-data-dir={}", user_data_dir.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-session-crashed-bubble")
        .arg("--hide-crash-restore-bubble")
        // A window with no tab gives CDP no page target to attach to.
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(stderr)
        .kill_on_drop(true)
        .spawn()?;

    let ws_url = wait_for_ws_url(&port_file, &mut child, user_data_dir).await?;
    tracing::info!(%ws_url, binary = %binary.path.display(), "browser launched");

    Ok(LaunchedBrowser { child, ws_url, binary })
}

/// Start the browser with **no automation flags at all**, pointed at a
/// sign-in page.
///
/// `--remote-debugging-port` (and `--remote-debugging-pipe`) make Chrome
/// report `navigator.webdriver === true`, and Google refuses sign-in on that
/// signal — "This browser or app may not be secure". That check exists to
/// stop credential phishing through embedded browsers, so the fix is to do
/// the sign-in in a genuinely un-automated window rather than to hide the
/// flag. Cookies live in the profile directory, so once the user is signed
/// in here, the CDP instance that reattaches to the same directory inherits
/// the session.
///
/// The caller must stop the CDP instance first: Chrome takes an exclusive
/// lock on a profile directory.
pub async fn launch_plain(
    binary: &BrowserBinary,
    user_data_dir: &Path,
    url: &str,
) -> Result<Child> {
    tokio::fs::create_dir_all(user_data_dir).await?;

    let child = Command::new(&binary.path)
        .arg(format!("--user-data-dir={}", user_data_dir.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;

    Ok(child)
}

/// Poll for the DevToolsActivePort file. Chrome writes the port on line 1 and
/// the browser-target path on line 2, only once the socket is actually
/// listening, which makes it a readiness signal as well as an address.
async fn wait_for_ws_url(
    port_file: &Path,
    child: &mut Child,
    user_data_dir: &Path,
) -> Result<String> {
    let deadline = tokio::time::Instant::now() + PORT_WAIT;

    while tokio::time::Instant::now() < deadline {
        if let Ok(contents) = tokio::fs::read_to_string(port_file).await {
            if let Some(url) = parse_devtools_port(&contents) {
                return Ok(url);
            }
        }

        // The usual failure is not slowness: it is the browser handing its
        // command line to an instance that already holds this profile and
        // exiting, which takes milliseconds. Waiting the full timeout to
        // then guess at the cause throws away an answer we already have.
        if let Some(status) = child.try_wait()? {
            return Err(AppError::Other(exit_diagnosis(status, user_data_dir).await));
        }

        tokio::time::sleep(PORT_POLL).await;
    }
    Err(AppError::DebugPortTimeout(PORT_WAIT))
}

fn stderr_log_path(user_data_dir: &Path) -> PathBuf {
    user_data_dir.join("browser-stderr.log")
}

/// Chrome takes an exclusive lock on a profile directory, named differently
/// per platform.
fn profile_lock(user_data_dir: &Path) -> Option<PathBuf> {
    ["SingletonLock", "lockfile"]
        .into_iter()
        .map(|n| user_data_dir.join(n))
        .find(|p| p.symlink_metadata().is_ok())
}

/// Say why the browser quit, in terms of what the user can do about it.
async fn exit_diagnosis(status: std::process::ExitStatus, user_data_dir: &Path) -> String {
    let mut msg = String::from("The browser quit immediately instead of opening");
    match status.code() {
        Some(0) => msg.push_str(
            " and reported success, which is what it does when it hands the \
             page to a window that is already open.",
        ),
        Some(code) => msg.push_str(&format!(" (exit code {code}).")),
        None => msg.push('.'),
    }

    if profile_lock(user_data_dir).is_some() {
        msg.push_str(
            " Another window is still using this app's browser profile — most \
             likely the sign-in window. Close every window it opened, then try \
             again.",
        );
    }

    if let Ok(log) = tokio::fs::read_to_string(stderr_log_path(user_data_dir)).await {
        let tail: String = log
            .trim()
            .chars()
            .rev()
            .take(STDERR_TAIL)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if !tail.is_empty() {
            msg.push_str(&format!("\n\nThe browser said:\n{tail}"));
        }
    }
    msg
}

/// Turn DevToolsActivePort's two lines into a websocket URL.
pub fn parse_devtools_port(contents: &str) -> Option<String> {
    let mut lines = contents.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let path = lines.next()?.trim();
    if path.is_empty() {
        // The file is written in two steps, so a truncated read is normal and
        // means "not ready yet", not "malformed".
        return None;
    }
    Some(format!("ws://127.0.0.1:{port}{path}"))
}

#[cfg(test)]
mod tests {
    use super::parse_devtools_port;

    #[test]
    fn reads_port_and_path() {
        let got = parse_devtools_port("54321\n/devtools/browser/abc-123\n");
        assert_eq!(got.as_deref(), Some("ws://127.0.0.1:54321/devtools/browser/abc-123"));
    }

    #[test]
    fn rejects_partial_write() {
        // Chrome writes the port first, then the path; reading in between
        // must not yield a portless URL.
        assert_eq!(parse_devtools_port("54321\n"), None);
        assert_eq!(parse_devtools_port("54321"), None);
        assert_eq!(parse_devtools_port(""), None);
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse_devtools_port("not-a-port\n/devtools/browser/x"), None);
    }
}

#[cfg(test)]
mod launch_diagnosis_tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wjb-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_unlocked_profile_reports_no_lock() {
        let d = tmp("unlocked");
        assert!(profile_lock(&d).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_windows_lock_file_is_recognised() {
        let d = tmp("winlock");
        std::fs::write(d.join("lockfile"), "").unwrap();
        assert!(profile_lock(&d).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_singletonlock_symlink_still_counts_as_locked() {
        // Chrome's SingletonLock points at <host>-<pid> and is routinely
        // dangling; `metadata` follows the link and would miss it, which is
        // why the check uses symlink_metadata.
        let d = tmp("singleton");
        std::os::unix::fs::symlink("nonexistent-host-1234", d.join("SingletonLock")).unwrap();
        assert!(d.join("SingletonLock").metadata().is_err(), "precondition");
        assert!(profile_lock(&d).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn a_locked_profile_is_named_as_the_thing_in_the_way() {
        let d = tmp("diag-locked");
        std::fs::write(d.join("lockfile"), "").unwrap();
        let status = std::process::Command::new("true")
            .status()
            .or_else(|_| std::process::Command::new("cmd").args(["/C", "exit 0"]).status())
            .unwrap();

        let msg = exit_diagnosis(status, &d).await;
        assert!(msg.contains("quit immediately"), "{msg}");
        assert!(msg.contains("still using this app's browser profile"), "{msg}");
        assert!(msg.contains("sign-in window"), "{msg}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn the_browsers_own_words_are_quoted_back() {
        let d = tmp("diag-stderr");
        std::fs::write(stderr_log_path(&d), "Failed to create a ProcessSingleton").unwrap();
        let status = std::process::Command::new("true")
            .status()
            .or_else(|_| std::process::Command::new("cmd").args(["/C", "exit 0"]).status())
            .unwrap();

        let msg = exit_diagnosis(status, &d).await;
        assert!(msg.contains("The browser said:"), "{msg}");
        assert!(msg.contains("ProcessSingleton"), "{msg}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn a_long_log_is_quoted_from_the_end_where_the_error_is() {
        let d = tmp("diag-tail");
        let mut log = "noise\n".repeat(4_000);
        log.push_str("THE ACTUAL ERROR");
        std::fs::write(stderr_log_path(&d), &log).unwrap();
        let status = std::process::Command::new("true")
            .status()
            .or_else(|_| std::process::Command::new("cmd").args(["/C", "exit 0"]).status())
            .unwrap();

        let msg = exit_diagnosis(status, &d).await;
        assert!(msg.contains("THE ACTUAL ERROR"), "the tail was dropped");
        assert!(msg.len() < STDERR_TAIL + 600, "quoted too much: {}", msg.len());
        let _ = std::fs::remove_dir_all(&d);
    }
}
