//! Ask: AI chat with streaming.
//!
//! Providers:
//! - `openrouter`, `openai`, `custom`: OpenAI-compatible `/chat/completions` (SSE).
//!   Effort as `reasoning_effort` (OpenRouter: `reasoning.effort`).
//! - `anthropic`: Claude Messages API (SSE), effort as `output_config.effort`.
//!
//! The key comes from Credential Manager (`ai.<provider>`) and only leaves Rust in the
//! Authorization header. Chunks go to the frontend as `ai://delta`; `ai_cancel` stops
//! a running stream.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, State};

use crate::secrets;

const SYSTEM_PROMPT: &str = "You are Ask, a fast assistant in a small notch at the top edge of the screen. \
Answer concisely and directly in the language of the question. No markdown overhead: short paragraphs, lists only when needed.";

/// Claude models where the server falls back to a suitable model on refusal
/// (`fallbacks: "default"`).
const CLAUDE_FALLBACK_MODELS: &[&str] = &["claude-opus-5-5", "claude-fable-5-1", "claude-opus-5", "claude-sonnet-5-5"];

#[derive(Clone, Deserialize)]
pub struct Msg {
    role: String,
    content: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatConfig {
    pub provider: String,
    pub base_url: Option<String>,
    pub model: String,
    /// low | medium | high | xhigh
    pub effort: Option<String>,
}

#[derive(Default)]
pub struct AiState {
    cancelled: Mutex<HashSet<String>>,
}

#[derive(Clone, Serialize)]
struct Delta<'a> {
    id: &'a str,
    text: &'a str,
}

#[tauri::command]
pub async fn ai_chat(id: String, config: ChatConfig, messages: Vec<Msg>, app: AppHandle, state: State<'_, AiState>) -> Result<(), String> {
    let key = secrets::read(&format!("ai.{}", config.provider)).ok_or("no-key")?;
    let result = stream_chat(&config, &key, &messages, |text| {
        let _ = app.emit("ai://delta", Delta { id: &id, text });
    }, || state.cancelled.lock().unwrap().contains(&id))
    .await;
    state.cancelled.lock().unwrap().remove(&id);
    result
}

#[tauri::command]
pub fn ai_cancel(id: String, state: State<'_, AiState>) {
    state.cancelled.lock().unwrap().insert(id);
}

/// Core without Tauri, so backend tests can use it too.
pub async fn stream_chat(
    config: &ChatConfig,
    key: &str,
    messages: &[Msg],
    mut on_delta: impl FnMut(&str),
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    let model = config.model.trim();
    if model.is_empty() {
        return Err("No model set".into());
    }
    let effort = config.effort.as_deref().filter(|e| !e.is_empty());
    let anthropic = config.provider == "anthropic";

    let url = match config.provider.as_str() {
        "anthropic" => "https://api.anthropic.com/v1/messages".to_string(),
        "openai" => "https://api.openai.com/v1/chat/completions".to_string(),
        "openrouter" => "https://openrouter.ai/api/v1/chat/completions".to_string(),
        "custom" => {
            let base = validate_custom_base_url(config.base_url.as_deref().unwrap_or(""))?;
            format!("{base}/chat/completions")
        }
        other => return Err(format!("Unknown provider: {other}")),
    };

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        // Reasoning models can think for a while before the first token.
        .read_timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;

    let request = if anthropic {
        let mut body = json!({
            "model": model,
            "max_tokens": 64000,
            "stream": true,
            "system": SYSTEM_PROMPT,
            "messages": messages.iter().map(|m| json!({ "role": m.role, "content": m.content })).collect::<Vec<_>>(),
        });
        if let Some(e) = effort {
            body["output_config"] = json!({ "effort": e });
        }
        let mut req = client.post(&url).header("x-api-key", key).header("anthropic-version", "2023-06-01");
        if CLAUDE_FALLBACK_MODELS.contains(&model) {
            body["fallbacks"] = json!("default");
            req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
        }
        req.json(&body)
    } else {
        let mut all = vec![json!({ "role": "system", "content": SYSTEM_PROMPT })];
        all.extend(messages.iter().map(|m| json!({ "role": m.role, "content": m.content })));
        let mut body = json!({ "model": model, "stream": true, "messages": all });
        if let Some(e) = effort {
            if config.provider == "openrouter" {
                body["reasoning"] = json!({ "effort": e });
            } else {
                body["reasoning_effort"] = json!(e);
            }
        }
        let mut req = client.post(&url).bearer_auth(key);
        if config.provider == "openrouter" {
            req = req.header("X-Title", "Notch");
        }
        req.json(&body)
    };

    let mut res = request.send().await.map_err(|e| format!("No connection: {}", short(&e.to_string())))?;
    if !res.status().is_success() {
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        return Err(http_error(status, &text));
    }

    // Read SSE line by line on raw bytes so multi-byte UTF-8 chars split across chunks stay intact.
    let mut buffer: Vec<u8> = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| format!("Connection lost: {}", short(&e.to_string())))? {
        if cancelled() {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk);
        for line in drain_sse_lines(&mut buffer) {
            let Some(data) = line.trim().strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                return Ok(());
            }
            let Ok(event) = serde_json::from_str::<Value>(data) else { continue };
            if let Some(msg) = sse_error(&event) {
                return Err(msg);
            }
            let text = if anthropic {
                (event["type"] == "content_block_delta" && event["delta"]["type"] == "text_delta")
                    .then(|| event["delta"]["text"].as_str())
                    .flatten()
            } else {
                event["choices"][0]["delta"]["content"].as_str()
            };
            if let Some(t) = text.filter(|t| !t.is_empty()) {
                on_delta(t);
            }
        }
    }
    Ok(())
}

fn http_error(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().or(v["message"].as_str()).map(str::to_string))
        .unwrap_or_else(|| body.chars().take(140).collect());
    match status {
        401 | 403 => format!("Key rejected ({status}) – {}", short(&detail)),
        404 => format!("Not found (404) – check base URL or model. {}", short(&detail)),
        429 => "Rate limit reached (429) – wait a moment".into(),
        _ => format!("Error {status}: {}", short(&detail)),
    }
}

fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() > 160 { format!("{}…", s.chars().take(160).collect::<String>()) } else { s.to_string() }
}

fn validate_custom_base_url(raw: &str) -> Result<String, String> {
    let base = raw.trim().trim_end_matches('/');
    if let Some(rest) = base.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if !host.is_empty() && !host.starts_with(':') {
            return Ok(base.to_string());
        }
        return Err("Base URL must include a host".into());
    }
    if let Some(rest) = base.strip_prefix("http://") {
        let local_ok = ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| {
            rest.strip_prefix(h)
                .is_some_and(|after| after.is_empty() || after.starts_with(':') || after.starts_with('/'))
        });
        if local_ok {
            return Ok(base.to_string());
        }
    }
    Err("Base URL must start with https:// (or http://localhost)".into())
}

fn drain_sse_lines(buf: &mut Vec<u8>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
        let line: Vec<u8> = buf.drain(..=pos).collect();
        lines.push(String::from_utf8_lossy(&line).into_owned());
    }
    lines
}

fn sse_error(event: &Value) -> Option<String> {
    event
        .get("error")
        .filter(|v| !v.is_null())
        .map(|err| err["message"].as_str().unwrap_or("Error from provider").to_string())
}

#[cfg(test)]
mod tests {
    use super::{drain_sse_lines, sse_error, validate_custom_base_url};
    use serde_json::json;

    #[test]
    fn custom_base_url_rejects_host_prefix_spoof() {
        assert!(validate_custom_base_url("http://localhost.attacker.example/v1").is_err());
        assert!(validate_custom_base_url("http://127.0.0.1.evil.com").is_err());
        assert!(validate_custom_base_url("http://localhost:8080/v1").is_ok());
        assert!(validate_custom_base_url("http://127.0.0.1:11434").is_ok());
        assert!(validate_custom_base_url("https://api.example.com/v1").is_ok());
    }

    #[test]
    fn sse_utf8_reassembles_split_multibyte_char() {
        let full = "data: {\"t\":\"€😀\"}\n".as_bytes();
        let mut buf = Vec::new();
        buf.extend_from_slice(&full[..14]);
        assert!(drain_sse_lines(&mut buf).is_empty());
        buf.extend_from_slice(&full[14..]);
        let lines = drain_sse_lines(&mut buf);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("€😀"));
    }

    #[test]
    fn sse_null_error_is_ignored() {
        assert_eq!(sse_error(&json!({ "error": null })), None);
        assert_eq!(sse_error(&json!({ "error": { "message": "boom" } })).as_deref(), Some("boom"));
        assert_eq!(sse_error(&json!({ "error": {} })).as_deref(), Some("Error from provider"));
    }
}
