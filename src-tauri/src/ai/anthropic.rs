//! Claude access over raw HTTP. There is no official Anthropic SDK for Rust,
//! and the call lives on the Rust side so the API key never reaches a webview.

use crate::ai::{
    extract_api_error, extract_json, Completion, CompletionResult, ConnectionCheck, Provider, Usage,
};
use crate::error::{AppError, Result};

const API_BASE: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2023-06-01";

pub struct AnthropicClient {
    http: reqwest::Client,
    api_key: String,
}

impl AnthropicClient {
    pub fn new(api_key: String) -> Self {
        Self {
            http: reqwest::Client::new(),
            api_key,
        }
    }

    pub async fn complete(&self, model: &str, req: &Completion) -> Result<CompletionResult> {
        let mut body = serde_json::json!({
            "model": model,
            "max_tokens": req.max_tokens,
            // Adaptive is the only on-mode on current models, and on Opus 5.5
            // thinking cannot be disabled at all.
            "thinking": { "type": "adaptive" },
            // The profile and rubric are identical across a whole ranking
            // run; marking the prefix cacheable is what keeps repeat runs
            // cheap. Verify with usage.cache_read_input_tokens.
            "system": [{
                "type": "text",
                "text": req.system,
                "cache_control": { "type": "ephemeral" }
            }],
            "messages": [{ "role": "user", "content": req.user }],
        });

        let mut output_config = serde_json::json!({ "effort": "medium" });
        if let Some(schema) = &req.json_schema {
            // Structured outputs, not an assistant prefill: prefills return
            // 400 on every current model.
            output_config["format"] =
                serde_json::json!({ "type": "json_schema", "schema": schema });
        }
        body["output_config"] = output_config;

        let response = self
            .http
            .post(format!("{API_BASE}/v1/messages"))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION)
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
            .map_err(|e| AppError::Other(format!("unreadable response from the API: {e}")))?;

        // A safety decline arrives as HTTP 200 with stop_reason "refusal",
        // so the status check above does not catch it.
        if parsed["stop_reason"].as_str() == Some("refusal") {
            return Err(AppError::Other(format!(
                "Claude declined this request ({}). Try rewording the portfolio or job text.",
                parsed["stop_details"]["category"].as_str().unwrap_or("no category")
            )));
        }

        let content = parsed["content"]
            .as_array()
            .and_then(|blocks| {
                blocks
                    .iter()
                    .find(|b| b["type"] == "text")
                    .and_then(|b| b["text"].as_str())
            })
            .unwrap_or_default();

        let u = &parsed["usage"];
        Ok(CompletionResult {
            text: extract_json(content).to_string(),
            model: parsed["model"].as_str().unwrap_or(model).to_string(),
            usage: Usage {
                // Cache *writes* are billed above the input rate; folding
                // them in here slightly understates cost, which is why the
                // logged figure is labelled an estimate.
                input_tokens: u["input_tokens"].as_u64().unwrap_or(0)
                    + u["cache_creation_input_tokens"].as_u64().unwrap_or(0),
                output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
                cached_input_tokens: u["cache_read_input_tokens"].as_u64().unwrap_or(0),
            },
            // Thinking tokens count against max_tokens, and on Opus 5.5
            // thinking cannot be turned off — so this trips long before the
            // visible text looks anywhere near the ceiling.
            truncated: parsed["stop_reason"].as_str() == Some("max_tokens"),
            cost_usd: None,
        })
    }

    /// Validate the key against `GET /v1/models`.
    ///
    /// Deliberately not a Messages call: listing models costs nothing, while
    /// a "say hi" round trip bills real tokens, and on Claude Opus 5.5
    /// thinking cannot be switched off, so even a trivial prompt is not free.
    pub async fn test_connection(&self, configured_model: &str) -> Result<ConnectionCheck> {
        let response = self
            .http
            .get(format!("{API_BASE}/v1/models?limit=100"))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", API_VERSION)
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
            .map_err(|e| AppError::Other(format!("unreadable response from the API: {e}")))?;

        let available_models: Vec<String> = parsed["data"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|m| m["id"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        Ok(ConnectionCheck {
            configured_model_available: available_models.iter().any(|m| m == configured_model),
            configured_model: configured_model.to_string(),
            provider: Provider::Anthropic.as_str().to_string(),
            available_models,
            ok: true,
        })
    }
}
