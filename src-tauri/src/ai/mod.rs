pub mod anthropic;
pub mod claude_code;
pub mod openai;
pub mod prompts;

use crate::error::Result;
use serde::{Deserialize, Serialize};

pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5-5";
pub const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Anthropic,
    OpenAi,
    /// The locally installed Claude Code CLI, signed in by the user.
    ClaudeCode,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::ClaudeCode => "claude_code",
        }
    }

    /// Unknown values fall back to Anthropic rather than erroring: the
    /// setting is free text in the database, and a typo should not make the
    /// Settings panel unopenable.
    pub fn parse(s: &str) -> Self {
        match s {
            "openai" => Self::OpenAi,
            "claude_code" => Self::ClaudeCode,
            _ => Self::Anthropic,
        }
    }
}

/// One model call. `system` is kept separate because it is the cacheable
/// prefix: the profile and rubric are identical across a whole ranking run,
/// and only the job list changes.
#[derive(Debug, Clone)]
pub struct Completion {
    pub system: String,
    pub user: String,
    pub max_tokens: u32,
    /// When set, the provider is asked to return JSON matching this schema
    /// rather than prose.
    pub json_schema: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompletionResult {
    pub text: String,
    pub model: String,
    pub usage: Usage,
    /// The answer hit the output ceiling and stops mid-sentence. Parsing it
    /// as JSON would fail with a syntax error that says nothing about the
    /// real problem, so callers check this first.
    pub truncated: bool,
    /// The real cost, when the backend reports one. The Claude Code CLI
    /// does; the HTTP providers do not, so for those it stays None and the
    /// price table is consulted instead.
    pub cost_usd: Option<f64>,
}

impl CompletionResult {
    /// What this call cost: the reported figure when there is one, our own
    /// estimate otherwise, and None when neither is knowable.
    pub fn cost(&self, provider: Provider) -> Option<f64> {
        self.cost_usd.or_else(|| estimate_cost(provider, &self.model, &self.usage))
    }
}

/// Published per-million-token prices for the models this app defaults to.
/// Returns None for anything else — notably every OpenAI-compatible endpoint,
/// whose pricing we cannot know. Callers must show "unknown", never zero.
pub fn price_per_mtok(provider: Provider, model: &str) -> Option<(f64, f64, f64)> {
    if provider != Provider::Anthropic {
        return None;
    }
    // (input, output, cache read)
    Some(match model {
        "claude-opus-5-5" => (4.0, 20.0, 0.20),
        "claude-opus-5" => (5.0, 25.0, 0.50),
        "claude-sonnet-5-5" => (2.0, 10.0, 0.20),
        "claude-haiku-5-5" => (0.10, 0.50, 0.01),
        _ => return None,
    })
}

pub fn estimate_cost(provider: Provider, model: &str, usage: &Usage) -> Option<f64> {
    let (inp, out, cache) = price_per_mtok(provider, model)?;
    // Cached tokens are billed at the cache-read rate, and the API reports
    // them separately from input_tokens — so they are added, not subtracted.
    Some(
        (usage.input_tokens as f64 * inp
            + usage.output_tokens as f64 * out
            + usage.cached_input_tokens as f64 * cache)
            / 1_000_000.0,
    )
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionCheck {
    pub ok: bool,
    pub provider: String,
    pub configured_model: String,
    /// Model ids the key can see, in whatever order the endpoint returns.
    pub available_models: Vec<String>,
    /// True when `configured_model` appears in `available_models`.
    pub configured_model_available: bool,
}

/// Enum dispatch rather than `dyn Trait`: there is a small fixed set of
/// providers, and this avoids an `async_trait` dependency for no benefit.
pub enum AiClient {
    Anthropic(anthropic::AnthropicClient),
    OpenAi(openai::OpenAiClient),
    ClaudeCode(claude_code::ClaudeCodeClient),
}

impl AiClient {
    pub async fn test_connection(&self, model: &str) -> Result<ConnectionCheck> {
        match self {
            Self::Anthropic(c) => c.test_connection(model).await,
            Self::OpenAi(c) => c.test_connection(model).await,
            Self::ClaudeCode(c) => c.test_connection(model).await,
        }
    }

    pub async fn complete(&self, model: &str, req: &Completion) -> Result<CompletionResult> {
        match self {
            Self::Anthropic(c) => c.complete(model, req).await,
            Self::OpenAi(c) => c.complete(model, req).await,
            Self::ClaudeCode(c) => c.complete(model, req).await,
        }
    }

    pub fn provider(&self) -> Provider {
        match self {
            Self::Anthropic(_) => Provider::Anthropic,
            Self::OpenAi(_) => Provider::OpenAi,
            Self::ClaudeCode(_) => Provider::ClaudeCode,
        }
    }
}

/// Models sometimes wrap JSON in prose or a fenced block even when asked not
/// to. Pull out the first balanced JSON value rather than failing the run.
pub(crate) fn extract_json(text: &str) -> &str {
    find_json(text).unwrap_or_else(|| text.trim())
}

/// Drop a reasoning model's `<think>` block.
///
/// Several OpenAI-compatible models put their reasoning in the content field
/// rather than a separate one, and that reasoning often quotes the requested
/// shape back as an example. Searching it for JSON would find that example
/// instead of the answer, so it is removed before anything else looks at it.
fn strip_reasoning(text: &str) -> &str {
    for close in ["</think>", "</thinking>", "</reasoning>"] {
        if let Some(i) = text.rfind(close) {
            return &text[i + close.len()..];
        }
    }
    text
}

/// The first bracket that actually begins a parseable JSON value, or None
/// when the reply contains no JSON at all.
///
/// Locating brackets by position alone is not enough: prose routinely
/// contains one. A reply reading `[unknown], but the title...` would be
/// handed to the parser as an array and fail at column 2, blaming JSON for
/// an answer that was never JSON. serde does the scanning here, so a
/// candidate is only accepted once it has been parsed.
pub(crate) fn find_json(text: &str) -> Option<&str> {
    let trimmed = strip_reasoning(text).trim();
    for (i, _) in trimmed.char_indices().filter(|(_, c)| *c == '{' || *c == '[') {
        let rest = &trimmed[i..];
        let mut stream =
            serde_json::Deserializer::from_str(rest).into_iter::<serde_json::Value>();
        if let Some(Ok(_)) = stream.next() {
            return Some(&rest[..stream.byte_offset()]);
        }
    }
    None
}

/// Anthropic returns `{"error":{"message":...}}`; OpenAI-compatible servers
/// return the same shape. Fall back to the raw body so an unexpected
/// response (a proxy's HTML error page, say) still reaches the user instead
/// of being swallowed.
pub(crate) fn extract_api_error(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| body.chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::{extract_api_error, Provider};

    use super::{extract_json, find_json};

    #[test]
    fn a_reasoning_block_is_dropped_before_the_search() {
        // The dangerous case: the model restates the schema while thinking,
        // so the first parseable JSON is an example, not the answer.
        let reply = "<think>I should reply like {\"rankings\":[]} — an example.\
                     </think>{\"rankings\":[{\"external_id\":\"9\",\"score\":70}]}";
        assert_eq!(
            find_json(reply),
            Some(r#"{"rankings":[{"external_id":"9","score":70}]}"#)
        );
    }

    #[test]
    fn an_unclosed_reasoning_block_leaves_nothing_to_parse() {
        // Better to report no JSON than to mine the reasoning for one.
        assert_eq!(find_json("<think>still thinking about it"), None);
    }

    #[test]
    fn a_bracket_inside_prose_is_not_mistaken_for_json() {
        // The reply that caused this: prose containing "[unknown]" was
        // sliced from that bracket and reported as broken JSON.
        let reply = "The id was [unknown], but title. 91. Nothing blocking.";
        assert_eq!(find_json(reply), None);
        // Falling back to the whole reply is what lets the caller show the
        // user what the model actually said.
        assert_eq!(extract_json(reply), reply);
    }

    #[test]
    fn plain_json_is_returned_as_is() {
        let v = r#"{"rankings":[{"external_id":"7","score":90}]}"#;
        assert_eq!(extract_json(v), v);
    }

    #[test]
    fn json_after_a_preamble_is_found() {
        let reply = "Here are the rankings:\n\n{\"rankings\":[]}";
        assert_eq!(find_json(reply), Some(r#"{"rankings":[]}"#));
    }

    #[test]
    fn a_fenced_block_is_unwrapped() {
        let reply = "```json\n{\"rankings\":[]}\n```";
        assert_eq!(find_json(reply), Some(r#"{"rankings":[]}"#));
    }

    #[test]
    fn trailing_prose_after_the_value_is_dropped() {
        let reply = r#"{"rankings":[]} — let me know if you want more detail."#;
        assert_eq!(find_json(reply), Some(r#"{"rankings":[]}"#));
    }

    #[test]
    fn a_bracket_in_prose_before_real_json_is_skipped() {
        let reply = "Scores [see below] follow:\n{\"rankings\":[{\"score\":1}]}";
        assert_eq!(find_json(reply), Some(r#"{"rankings":[{"score":1}]}"#));
    }

    #[test]
    fn truncated_json_is_not_passed_off_as_valid() {
        // The caller checks the truncation flag first, but if it ever got
        // here it must not be reported as a successful extraction.
        assert_eq!(find_json(r#"{"rankings":[{"external_id":"1","score":4"#), None);
    }

    #[test]
    fn a_string_containing_a_brace_does_not_end_the_value_early() {
        let reply = r#"{"reasons":"they use {braces} in the title"}"#;
        assert_eq!(find_json(reply), Some(reply));
    }

    #[test]
    fn reads_the_api_error_message() {
        let body = r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
        assert_eq!(extract_api_error(body), "invalid x-api-key");
    }

    #[test]
    fn falls_back_to_the_raw_body() {
        assert_eq!(extract_api_error("<html>502</html>"), "<html>502</html>");
    }

    #[test]
    fn truncates_a_huge_body() {
        assert_eq!(extract_api_error(&"x".repeat(1000)).len(), 300);
    }

    #[test]
    fn unwraps_json_from_a_fenced_block() {
        let raw = "Here you go:\n```json\n{\"a\": 1}\n```";
        assert_eq!(super::extract_json(raw), "{\"a\": 1}");
    }

    #[test]
    fn leaves_bare_json_untouched() {
        assert_eq!(super::extract_json("  [1,2]  "), "[1,2]");
    }

    #[test]
    fn cost_is_unknown_for_openai_compatible_endpoints() {
        let usage = super::Usage { input_tokens: 1000, output_tokens: 1000, cached_input_tokens: 0 };
        assert!(super::estimate_cost(Provider::OpenAi, "gpt-4o", &usage).is_none());
        assert!(super::estimate_cost(Provider::Anthropic, "some-future-model", &usage).is_none());
    }

    #[test]
    fn cost_uses_published_opus_pricing() {
        let usage = super::Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cached_input_tokens: 1_000_000,
        };
        let cost = super::estimate_cost(Provider::Anthropic, "claude-opus-5-5", &usage).unwrap();
        // 4 + 20 + 0.20
        assert!((cost - 24.20).abs() < 1e-9, "got {cost}");
    }

    #[test]
    fn provider_round_trips_and_tolerates_junk() {
        assert_eq!(Provider::parse(Provider::OpenAi.as_str()), Provider::OpenAi);
        assert_eq!(Provider::parse(Provider::Anthropic.as_str()), Provider::Anthropic);
        assert_eq!(Provider::parse("wat"), Provider::Anthropic);
    }
}
