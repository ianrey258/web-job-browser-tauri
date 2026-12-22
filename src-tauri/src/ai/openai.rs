//! OpenAI-compatible access over raw HTTP.
//!
//! The base URL is user-supplied so the same client covers OpenAI itself,
//! Azure OpenAI, OpenRouter, and local servers such as Ollama or LM Studio.
//! That also means the API key is sent to whatever host the user configures —
//! the Settings panel says so next to the field.

use crate::ai::{
    extract_api_error, extract_json, Completion, CompletionResult, ConnectionCheck, Provider, Usage,
};
use crate::error::{AppError, Result};

pub struct OpenAiClient {
    http: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl OpenAiClient {
    pub fn new(api_key: String, base_url: &str) -> Self {
        Self {
            http: reqwest::Client::new(),
            api_key,
            base_url: normalise_base_url(base_url),
        }
    }

    pub async fn complete(&self, model: &str, req: &Completion) -> Result<CompletionResult> {
        let mut body = serde_json::json!({
            "model": model,
            // `max_tokens`, not `max_completion_tokens`: the former is what
            // every OpenAI-compatible server accepts (MiniMax, OpenRouter,
            // Ollama, LM Studio), which is the whole point of this client.
            // Clamped: an endpoint rejects a ceiling above its model's own
            // output limit with a 400, and we cannot know that limit for a
            // user-supplied host. Callers handle a short ceiling by splitting
            // the batch, which needs no knowledge of the model at all.
            "max_tokens": req.max_tokens.min(8_192),
            "messages": [
                { "role": "system", "content": req.system },
                { "role": "user", "content": req.user },
            ],
        });

        if req.json_schema.is_some() {
            // `json_object` rather than `json_schema`: the schema form is an
            // OpenAI extension many compatible servers reject outright. The
            // schema itself is stated in the prompt, and the caller
            // validates what comes back.
            body["response_format"] = serde_json::json!({ "type": "json_object" });
        }

        let response = self
            .http
            .post(format!("{}/chat/completions", self.base_url))
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await?;

        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(AppError::Api {
                status: status.as_u16(),
                message: extract_api_error(&text),
            });
        }

        let parsed: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| AppError::Other(format!("unreadable response from {}: {e}", self.base_url)))?;

        let message = &parsed["choices"][0]["message"];
        let content = message["content"].as_str().unwrap_or_default();

        // Some endpoints return the whole answer under `reasoning_content`
        // and leave `content` empty. Reporting that as an empty reply would
        // hide what actually came back.
        let content = if content.trim().is_empty() {
            message["reasoning_content"].as_str().unwrap_or(content)
        } else {
            content
        };

        let u = &parsed["usage"];
        let cached = u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
        Ok(CompletionResult {
            text: extract_json(content).to_string(),
            model: parsed["model"].as_str().unwrap_or(model).to_string(),
            usage: Usage {
                // prompt_tokens includes cached ones; keep them from being
                // counted twice.
                input_tokens: u["prompt_tokens"].as_u64().unwrap_or(0).saturating_sub(cached),
                output_tokens: u["completion_tokens"].as_u64().unwrap_or(0),
                cached_input_tokens: cached,
            },
            truncated: parsed["choices"][0]["finish_reason"].as_str() == Some("length"),
            cost_usd: None,
        })
    }

    /// Validate the key against `GET {base}/models` — free on every
    /// OpenAI-compatible server, unlike a chat completion.
    pub async fn test_connection(&self, configured_model: &str) -> Result<ConnectionCheck> {
        let response = self
            .http
            .get(format!("{}/models", self.base_url))
            .bearer_auth(&self.api_key)
            .send()
            .await?;

        let status = response.status();
        let body = response.text().await?;

        if !status.is_success() {
            return Err(AppError::Api {
                status: status.as_u16(),
                message: extract_api_error(&body),
            });
        }

        let parsed: serde_json::Value = serde_json::from_str(&body)
            .map_err(|e| AppError::Other(format!("unreadable response from {}: {e}", self.base_url)))?;

        let mut available_models: Vec<String> = parsed["data"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|m| m["id"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        // OpenAI returns these in creation order, which puts ancient models
        // first; local servers return arbitrary order. Sorting makes the
        // Settings dropdown predictable regardless of backend.
        available_models.sort();

        Ok(ConnectionCheck {
            configured_model_available: available_models.iter().any(|m| m == configured_model),
            configured_model: configured_model.to_string(),
            provider: Provider::OpenAi.as_str().to_string(),
            available_models,
            ok: true,
        })
    }
}

/// Trim trailing slashes so `.../v1` and `.../v1/` both work. Anything more
/// clever (guessing a missing `/v1`) would break Azure and OpenRouter, whose
/// paths differ, so the UI asks for the full base instead.
fn normalise_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

#[cfg(test)]
mod tests {
    use super::normalise_base_url;

    #[test]
    fn trims_trailing_slashes_and_space() {
        assert_eq!(
            normalise_base_url("  https://api.openai.com/v1//  "),
            "https://api.openai.com/v1"
        );
    }

    #[test]
    fn leaves_a_clean_url_alone() {
        assert_eq!(
            normalise_base_url("http://localhost:11434/v1"),
            "http://localhost:11434/v1"
        );
    }
}
