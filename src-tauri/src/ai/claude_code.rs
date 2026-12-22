//! The Claude Code CLI as a local model backend.
//!
//! Anthropic has no OAuth flow a third-party app can use to reach the
//! Messages API on someone's behalf, so the alternative to pasting an API
//! key is to call a Claude the user has already signed in themselves. This
//! runs `claude --print` and reads its JSON result, which means the app
//! never sees a credential of any kind.
//!
//! Claude Code is an agent with file and shell tools, so every invocation is
//! locked down: `--restricted` removes the command-running tools and ignores
//! user, project and local settings; `--strict-mcp-config` with no config
//! loads no MCP servers; `--permission-prompts none` denies anything that
//! would otherwise ask; and the process runs in an empty scratch directory
//! rather than anywhere with the user's files in it.

use crate::ai::{extract_json, Completion, CompletionResult, ConnectionCheck, Usage};
use crate::error::{AppError, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Ranking a page of jobs is a real request; the default has to allow for a
/// slow one without hanging the UI forever.
const TIMEOUT_SECS: u64 = 300;

/// A ceiling per call, so a loop in our own code cannot quietly spend a lot
/// of the user's money.
const MAX_BUDGET_USD: &str = "2.00";

pub struct ClaudeCodeClient {
    program: PathBuf,
    /// True when the binary is a Windows `.cmd`/`.bat` shim, which
    /// CreateProcess cannot execute directly.
    needs_shell: bool,
    /// An empty directory to run in, so the agent's view of the filesystem
    /// contains nothing of the user's.
    workdir: PathBuf,
    /// Where the system prompt is written. A sibling of `workdir`, never
    /// inside it: `--restricted` confines the file tools to the working
    /// directory, and the prompt holds the user's CV and portfolio. Putting
    /// it in the directory the agent is standing in would mean the only
    /// thing protecting it is the tool-deny list.
    prompt_dir: PathBuf,
}

/// The fields of `claude --output-format json` that we rely on.
#[derive(Debug, Deserialize)]
struct CliResult {
    result: Option<String>,
    is_error: Option<bool>,
    stop_reason: Option<String>,
    /// Authoritative, unlike our own price table: the CLI knows the real
    /// rate for whatever plan or endpoint it is using.
    total_cost_usd: Option<f64>,
    usage: Option<CliUsage>,
    #[serde(default)]
    permission_denials: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct CliUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
}

impl ClaudeCodeClient {
    pub fn new(configured_path: Option<&str>, scratch: PathBuf) -> Result<Self> {
        let program = match configured_path.map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => PathBuf::from(p),
            None => discover().ok_or_else(|| {
                AppError::Other(
                    "Could not find the `claude` command. Install Claude Code and sign in, \
                     or set the path to it in Settings."
                        .into(),
                )
            })?,
        };

        let needs_shell = matches!(
            program.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
            Some("cmd") | Some("bat")
        );

        let workdir = scratch.join("run");
        let prompt_dir = scratch.join("prompts");
        for dir in [&workdir, &prompt_dir] {
            std::fs::create_dir_all(dir).map_err(|e| {
                AppError::Other(format!("could not create the scratch directory: {e}"))
            })?;
        }

        Ok(Self { program, needs_shell, workdir, prompt_dir })
    }

    fn command(&self) -> Command {
        let mut cmd = if self.needs_shell {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(&self.program);
            c
        } else {
            Command::new(&self.program)
        };
        cmd.current_dir(&self.workdir);
        // The CLI picks up configuration from the environment too; clear the
        // ones that would redirect it somewhere the user did not intend.
        cmd.env_remove("ANTHROPIC_BASE_URL");
        cmd.env_remove("ANTHROPIC_AUTH_TOKEN");
        cmd
    }

    /// Flags shared by every call. Each one is load-bearing — see the module
    /// comment before removing any of them.
    fn lockdown(cmd: &mut Command) {
        cmd.arg("--print")
            .arg("--output-format")
            .arg("json")
            // No shell or code-running tools, and no user/project settings,
            // so a CLAUDE.md or a hook cannot change what this call does.
            .arg("--restricted")
            // No MCP servers, from any configuration file.
            .arg("--strict-mcp-config")
            // Nobody is watching a prompt, so anything that would ask is
            // denied instead of hanging.
            .arg("--permission-prompts")
            .arg("none")
            .arg("--no-session-persistence")
            .arg("--max-budget-usd")
            .arg(MAX_BUDGET_USD);

        // Everything left after --restricted. This app only ever needs text
        // back; it never wants the agent touching anything.
        for tool in [
            "Read",
            "Write",
            "Edit",
            "NotebookEdit",
            "Glob",
            "Grep",
            "Task",
            "WebSearch",
            "WebFetch",
            "TodoWrite",
            "Artifact",
        ] {
            cmd.arg("--disallowed-tools").arg(tool);
        }
    }

    pub async fn complete(&self, model: &str, req: &Completion) -> Result<CompletionResult> {
        let mut cmd = self.command();
        Self::lockdown(&mut cmd);
        cmd.arg("--model").arg(model);

        // Written to a file rather than passed as an argument. A Windows
        // `.cmd` shim has to be run through cmd.exe, whose command line caps
        // at 8,191 characters — far below a portfolio plus rubric — and the
        // failure is a bare "The command line is too long".
        let system = SystemPromptFile::write(&self.prompt_dir, &system_for(req))?;
        cmd.arg("--system-prompt-file").arg(system.path());

        // The prompt goes in on stdin: a job description can be long, and
        // command-line length limits are far lower on Windows than the text
        // we routinely send.
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| AppError::Other(format!("could not start {:?}: {e}", self.program)))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(req.user.as_bytes()).await.ok();
            stdin.shutdown().await.ok();
        }

        let out = match tokio::time::timeout(
            std::time::Duration::from_secs(TIMEOUT_SECS),
            child.wait_with_output(),
        )
        .await
        {
            Ok(r) => r.map_err(|e| AppError::Other(format!("claude failed: {e}")))?,
            Err(_) => {
                return Err(AppError::Other(format!(
                    "claude did not answer within {TIMEOUT_SECS}s"
                )))
            }
        };

        // The prompt holds the user's portfolio, so it does not outlive the
        // call it was written for.
        drop(system);

        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() && stdout.trim().is_empty() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(AppError::Other(format!(
                "claude exited with {}: {}",
                out.status,
                first_line(&stderr)
            )));
        }

        let parsed: CliResult = serde_json::from_str(stdout.trim()).map_err(|e| {
            AppError::Other(format!(
                "could not read the CLI's JSON output: {e}. First line: {}",
                first_line(&stdout)
            ))
        })?;

        if parsed.is_error.unwrap_or(false) {
            let detail = parsed.result.as_deref().unwrap_or("no detail");
            // The CLI keeps its own credentials. Signing into the Claude
            // desktop app does not sign in the CLI, even the copy that app
            // ships, so say where the login actually has to happen.
            if detail.to_ascii_lowercase().contains("not logged in") {
                return Err(AppError::Other(format!(
                    "Claude Code is installed but not signed in. Open a \
                     terminal, run {} and then /login. Signing into the Claude \
                     desktop app does not sign in the CLI — it keeps its own \
                     credentials.",
                    self.program.display()
                )));
            }
            return Err(AppError::Other(format!("claude reported an error: {detail}")));
        }

        let text = parsed
            .result
            .ok_or_else(|| AppError::Other("claude returned no result text".into()))?;

        if !parsed.permission_denials.is_empty() {
            // Not fatal — the answer may still be complete — but it means
            // the prompt asked for something the lockdown refused.
            tracing::warn!(
                denials = parsed.permission_denials.len(),
                "the CLI denied a tool the prompt tried to use"
            );
        }

        let u = parsed.usage.unwrap_or(CliUsage {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
        });

        let text = if req.json_schema.is_some() { extract_json(&text).to_string() } else { text };

        Ok(CompletionResult {
            text,
            model: model.to_string(),
            usage: Usage {
                input_tokens: u.input_tokens,
                output_tokens: u.output_tokens,
                // Creation and read are both prefix tokens as far as the
                // app's display is concerned.
                cached_input_tokens: u.cache_read_input_tokens + u.cache_creation_input_tokens,
            },
            truncated: parsed.stop_reason.as_deref() == Some("max_tokens"),
            cost_usd: parsed.total_cost_usd,
        })
    }

    pub async fn test_connection(&self, model: &str) -> Result<ConnectionCheck> {
        let probe = Completion {
            system: "Answer with one word.".into(),
            user: "Reply with exactly: ok".into(),
            max_tokens: 16,
            json_schema: None,
        };
        let result = self.complete(model, &probe).await?;

        Ok(ConnectionCheck {
            ok: true,
            provider: "claude_code".into(),
            configured_model: model.to_string(),
            // The CLI exposes no model list, and inventing one would be
            // worse than admitting that: an empty list renders as "not
            // checked" rather than as "your model is missing".
            available_models: Vec::new(),
            configured_model_available: !result.text.trim().is_empty(),
        })
    }
}

/// A system prompt on disk for the length of one call.
///
/// It contains the user's CV and portfolio, so removal is tied to the value
/// being dropped rather than to reaching the end of the happy path — a
/// timeout or a spawn failure must not leave it behind.
struct SystemPromptFile(PathBuf);

impl SystemPromptFile {
    fn write(dir: &Path, contents: &str) -> Result<Self> {
        std::fs::create_dir_all(dir)
            .map_err(|e| AppError::Other(format!("could not create the scratch directory: {e}")))?;

        // Unique per call: two rankings running at once must not share one.
        let path = dir.join(format!(
            "system-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&path, contents)
            .map_err(|e| AppError::Other(format!("could not write the system prompt: {e}")))?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for SystemPromptFile {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0) {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(path = %self.0.display(), %e, "could not remove the system prompt file");
            }
        }
    }
}

/// Claude Code has no structured-output flag, so the schema has to be asked
/// for in words and checked on the way back.
fn system_for(req: &Completion) -> String {
    match &req.json_schema {
        None => req.system.clone(),
        Some(schema) => format!(
            "{}\n\nReply with JSON matching this schema and nothing else — no \
             prose, no explanation, no markdown fence:\n\n{}",
            req.system, schema
        ),
    }
}

fn first_line(s: &str) -> String {
    s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(300).collect()
}

/// Look for the CLI the way a shell would, plus the places the installers
/// put it when it is not on the app's inherited PATH.
pub fn discover() -> Option<PathBuf> {
    let names: &[&str] =
        if cfg!(windows) { &["claude.exe", "claude.cmd", "claude.bat"] } else { &["claude"] };

    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    // A desktop app launched from a menu often inherits a short PATH that
    // omits the per-user bin directories the installers use.
    let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?);
    let extra = [
        home.join(".local/bin"),
        home.join(".claude/local"),
        home.join("AppData/Local/Programs/claude"),
        home.join("AppData/Roaming/npm"),
    ];
    for dir in extra {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(schema: Option<serde_json::Value>) -> Completion {
        Completion {
            system: "Rank these jobs.".into(),
            user: "...".into(),
            max_tokens: 100,
            json_schema: schema,
        }
    }

    #[test]
    fn without_a_schema_the_system_prompt_is_passed_through_unchanged() {
        assert_eq!(system_for(&req(None)), "Rank these jobs.");
    }

    #[test]
    fn a_schema_is_asked_for_in_words_because_there_is_no_flag_for_it() {
        let s = system_for(&req(Some(serde_json::json!({"type": "object"}))));
        assert!(s.starts_with("Rank these jobs."));
        assert!(s.contains(r#"{"type":"object"}"#), "{s}");
        assert!(s.contains("no markdown fence"));
    }

    #[test]
    fn the_lockdown_flags_are_all_present() {
        // These are a security boundary, not a style choice: this test is
        // here so removing one shows up as a failure rather than as nothing.
        let mut cmd = Command::new("claude");
        ClaudeCodeClient::lockdown(&mut cmd);
        let args: Vec<String> =
            cmd.as_std().get_args().map(|a| a.to_string_lossy().into_owned()).collect();

        for required in [
            "--restricted",
            "--strict-mcp-config",
            "--permission-prompts",
            "none",
            "--no-session-persistence",
            "--max-budget-usd",
        ] {
            assert!(args.contains(&required.to_string()), "missing {required}: {args:?}");
        }
        for tool in ["Read", "Write", "Edit", "Task", "WebFetch"] {
            assert!(args.contains(&tool.to_string()), "{tool} was not denied: {args:?}");
        }
    }

    #[test]
    fn a_windows_shim_is_run_through_cmd_because_createprocess_cannot() {
        let c = ClaudeCodeClient {
            program: PathBuf::from("C:/npm/claude.cmd"),
            needs_shell: true,
            workdir: std::env::temp_dir(),
            prompt_dir: std::env::temp_dir(),
        };
        let cmd = c.command();
        assert_eq!(cmd.as_std().get_program().to_string_lossy(), "cmd");
    }

    #[test]
    fn a_plain_binary_is_run_directly() {
        let c = ClaudeCodeClient {
            program: PathBuf::from("/usr/bin/claude"),
            needs_shell: false,
            workdir: std::env::temp_dir(),
            prompt_dir: std::env::temp_dir(),
        };
        assert_eq!(c.command().as_std().get_program().to_string_lossy(), "/usr/bin/claude");
    }

    #[test]
    fn a_blank_configured_path_falls_back_to_discovery_rather_than_failing() {
        // The settings field is free text; an empty one means "find it".
        let e = ClaudeCodeClient::new(Some("   "), std::env::temp_dir());
        match (e, discover()) {
            (Ok(_), Some(_)) | (Err(_), None) => {}
            (Ok(_), None) => panic!("claimed to find a CLI that discovery says is absent"),
            (Err(e), Some(_)) => panic!("discovery found one but construction failed: {e}"),
        }
    }
}

#[cfg(test)]
mod signin_tests {
    use super::*;

    /// The exact JSON the CLI prints when it has no credentials. Captured
    /// from a real run against a Claude Code that had never been logged in.
    const NOT_LOGGED_IN: &str = r#"{
        "is_error": true,
        "subtype": "success",
        "stop_reason": "stop_sequence",
        "result": "Not logged in · Please run /login",
        "total_cost_usd": 0,
        "usage": {"input_tokens": 0, "output_tokens": 0,
                  "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}
    }"#;

    #[test]
    fn the_not_logged_in_reply_is_recognised_as_an_error() {
        let parsed: CliResult = serde_json::from_str(NOT_LOGGED_IN).unwrap();
        assert_eq!(parsed.is_error, Some(true));
        assert!(parsed.result.unwrap().to_ascii_lowercase().contains("not logged in"));
    }

    #[test]
    fn a_zero_cost_reply_is_not_mistaken_for_a_free_success() {
        // Every usage figure is zero because no request was made. Reporting
        // that as a successful, free call would be a lie in the spend total.
        let parsed: CliResult = serde_json::from_str(NOT_LOGGED_IN).unwrap();
        assert_eq!(parsed.total_cost_usd, Some(0.0));
        assert!(parsed.is_error.unwrap_or(false), "must be rejected before the usage is read");
    }

    #[test]
    fn subtype_success_does_not_override_is_error() {
        // The CLI sets subtype "success" alongside is_error true; keying off
        // subtype would treat a failed call as a good one.
        let parsed: CliResult = serde_json::from_str(NOT_LOGGED_IN).unwrap();
        assert_eq!(parsed.is_error, Some(true));
    }
}

#[cfg(test)]
mod system_prompt_file_tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wjb-sys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn the_prompt_is_written_and_then_removed() {
        let d = dir("lifecycle");
        let path = {
            let f = SystemPromptFile::write(&d, "SECRET PORTFOLIO TEXT").unwrap();
            assert_eq!(std::fs::read_to_string(f.path()).unwrap(), "SECRET PORTFOLIO TEXT");
            f.path().to_path_buf()
        };
        // The user's CV must not survive the call it was written for.
        assert!(!path.exists(), "the system prompt file was left on disk");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn two_calls_do_not_share_a_file() {
        let d = dir("unique");
        let a = SystemPromptFile::write(&d, "one").unwrap();
        let b = SystemPromptFile::write(&d, "two").unwrap();
        assert_ne!(a.path(), b.path());
        assert_eq!(std::fs::read_to_string(a.path()).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(b.path()).unwrap(), "two");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_directory_is_created_rather_than_failing() {
        let d = dir("nested").join("deeper");
        let f = SystemPromptFile::write(&d, "x").unwrap();
        assert!(f.path().exists());
        drop(f);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_long_prompt_never_reaches_the_command_line() {
        // The regression this guards: a portfolio-sized system prompt passed
        // as an argument overflows cmd.exe's 8,191-character limit and the
        // CLI dies with "The command line is too long".
        let d = dir("long");
        let huge = "x".repeat(50_000);
        let f = SystemPromptFile::write(&d, &huge).unwrap();

        let path_len = f.path().as_os_str().len();
        assert!(path_len < 300, "the path itself is too long: {path_len}");
        assert_eq!(std::fs::read_to_string(f.path()).unwrap().len(), 50_000);
        drop(f);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod isolation_tests {
    use super::*;

    #[test]
    fn the_portfolio_is_not_written_where_the_agent_is_standing() {
        // `--restricted` confines the file tools to the working directory.
        // If the system prompt lived there, the only thing keeping the CV
        // out of the agent's reach would be the tool-deny list.
        let scratch = std::env::temp_dir().join(format!("wjb-iso-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);

        let client = ClaudeCodeClient {
            program: PathBuf::from("/usr/bin/claude"),
            needs_shell: false,
            workdir: scratch.join("run"),
            prompt_dir: scratch.join("prompts"),
        };

        assert!(
            !client.prompt_dir.starts_with(&client.workdir),
            "the prompt directory is inside the agent's working directory"
        );
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn the_working_directory_is_left_empty() {
        let scratch = std::env::temp_dir().join(format!("wjb-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);

        let client = ClaudeCodeClient::new(Some("/usr/bin/claude"), scratch.clone()).unwrap();
        let f = SystemPromptFile::write(&client.prompt_dir, "CV TEXT").unwrap();

        let in_workdir: Vec<_> = std::fs::read_dir(&client.workdir).unwrap().collect();
        assert!(in_workdir.is_empty(), "the agent would see {} files", in_workdir.len());
        assert!(f.path().exists());

        drop(f);
        let _ = std::fs::remove_dir_all(&scratch);
    }
}
