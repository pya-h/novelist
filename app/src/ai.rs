use crate::domain::Settings;
use gloo_net::http::Request;
use gloo_timers::callback::Timeout;
use js_sys::{Array, Promise};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, future_to_promise};
use web_sys::ReadableStreamDefaultReader;

pub(crate) const REQUEST_TIMEOUT_MS: u32 = 30_000;
const TEMPERATURE: f64 = 0.9;
const ERROR_DETAIL_LIMIT: usize = 200;
/// A streamed reply may legitimately run long; this bounds the silence
/// between two chunks instead of the total duration.
pub(crate) const STREAM_IDLE_TIMEOUT_MS: u32 = 45_000;

pub(crate) struct Preset {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) base_url: &'static str,
    pub(crate) default_model: &'static str,
}

pub(crate) const PRESETS: [Preset; 4] = [
    Preset {
        id: "openrouter",
        label: "OpenRouter (free models)",
        base_url: "https://openrouter.ai/api/v1",
        default_model: "openrouter/free",
    },
    Preset {
        id: "groq",
        label: "Groq (free tier)",
        base_url: "https://api.groq.com/openai/v1",
        default_model: "openai/gpt-oss-20b",
    },
    Preset {
        id: "huggingface",
        label: "HuggingFace router (needs credits)",
        base_url: "https://router.huggingface.co/v1",
        default_model: "Qwen/Qwen4-35B-A3B",
    },
    Preset {
        id: "custom",
        label: "Custom endpoint",
        base_url: "",
        default_model: "",
    },
];

pub(crate) fn preset_by_id(id: &str) -> &'static Preset {
    PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[3])
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum AiError {
    NoKey,
    NoEndpoint,
    Timeout,
    Network,
    Status {
        code: u16,
        detail: String,
    },
    /// A mid-stream provider error event, carrying the provider's own message.
    ProviderMessage(String),
    Parse,
}

impl AiError {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::NoKey => "No API key configured — add one in Settings.".to_string(),
            Self::NoEndpoint => "No endpoint configured — set a base URL in Settings.".to_string(),
            Self::Timeout => "The AI request timed out.".to_string(),
            Self::Network => "Could not reach the AI provider (network error).".to_string(),
            Self::Status { code: 401, .. } => {
                "The provider rejected the API key (401) — check Settings.".to_string()
            }
            Self::Status { code: 429, .. } => {
                "The provider rate-limited the request (429) — try again shortly.".to_string()
            }
            Self::Status { code, detail } => format!("Provider error {code}: {detail}"),
            Self::ProviderMessage(detail) => {
                format!("The provider reported an error: {detail}")
            }
            Self::Parse => "The AI reply could not be parsed.".to_string(),
        }
    }
}

fn endpoint(base_url: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

// both guards run before any web API, so they are testable on the host
fn require_key(settings: &Settings) -> Result<(), AiError> {
    if settings.api_key.trim().is_empty() {
        Err(AiError::NoKey)
    } else {
        Ok(())
    }
}

fn require_endpoint(settings: &Settings) -> Result<(), AiError> {
    if settings.base_url.trim().is_empty() {
        Err(AiError::NoEndpoint)
    } else {
        Ok(())
    }
}

fn chat_body(model: &str, system: &str, user: &str) -> Value {
    json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        "temperature": TEMPERATURE,
    })
}

pub(crate) fn parse_chat_content(body: &str) -> Result<String, AiError> {
    let value: Value = serde_json::from_str(body).map_err(|_| AiError::Parse)?;
    value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or(AiError::Parse)
}

fn error_detail(body: &str) -> String {
    let provider_message = serde_json::from_str::<Value>(body).ok().and_then(|v| {
        v.pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    provider_message
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| {
            if body.trim().is_empty() {
                "no details provided".to_string()
            } else {
                body.chars().take(ERROR_DETAIL_LIMIT).collect()
            }
        })
}

pub(crate) fn parse_models_list(body: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = value
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    // Free OpenRouter models first, since that is the default preset.
    ids.sort_by_key(|id| !id.ends_with(":free"));
    ids
}

/// Races the request against a hard timeout so a hung provider can never
/// wedge the suggestion panel.
async fn send(
    fetch: impl std::future::Future<Output = Result<gloo_net::http::Response, gloo_net::Error>>
    + 'static,
    timeout_ms: u32,
) -> Result<(u16, String), AiError> {
    let fetch_promise = future_to_promise(async move {
        match fetch.await {
            Ok(response) => {
                let payload = json!({
                    "status": response.status(),
                    "body": response.text().await.unwrap_or_default(),
                });
                Ok(JsValue::from_str(&payload.to_string()))
            }
            Err(_) => Ok(JsValue::from_str("{\"net\":true}")),
        }
    });

    let outcome = race_timeout(fetch_promise, timeout_ms).await?;
    let raw = outcome.as_string().ok_or(AiError::Parse)?;
    let value: Value = serde_json::from_str(&raw).map_err(|_| AiError::Parse)?;
    if value.get("net").and_then(Value::as_bool) == Some(true) {
        return Err(AiError::Network);
    }
    let status = value
        .get("status")
        .and_then(Value::as_u64)
        .unwrap_or_default() as u16;
    let body = value
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok((status, body))
}

pub(crate) async fn chat(settings: &Settings, system: &str, user: &str) -> Result<String, AiError> {
    require_key(settings)?;
    require_endpoint(settings)?;
    let key = settings.api_key.trim();
    let body = chat_body(&settings.model, system, user).to_string();
    let request = Request::post(&endpoint(&settings.base_url, "chat/completions"))
        .header("Content-Type", "application/json")
        .header("Authorization", &format!("Bearer {key}"))
        .body(body)
        .map_err(|_| AiError::Network)?;
    let (status, text) = send(request.send(), REQUEST_TIMEOUT_MS).await?;
    if !(200..300).contains(&status) {
        return Err(AiError::Status {
            code: status,
            detail: error_detail(&text),
        });
    }
    parse_chat_content(&text)
}

/// One incremental piece of a streamed chat reply.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StreamDelta {
    pub(crate) content: String,
    pub(crate) reasoning: String,
}

/// Incremental parser for OpenAI-compatible SSE (`data: {...}` lines).
/// Chunks may split a line anywhere, so incomplete lines wait in a buffer.
#[derive(Default)]
pub(crate) struct SseParser {
    buffer: String,
    data_buffer: String,
    saw_sse: bool,
    done: bool,
    error: Option<String>,
}

impl SseParser {
    pub(crate) fn feed(&mut self, chunk: &str) -> Vec<StreamDelta> {
        self.buffer.push_str(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.buffer.find('\n') {
            let line: String = self.buffer.drain(..=pos).collect();
            if let Some(delta) = self.handle_line(line.trim_end()) {
                out.push(delta);
            }
        }
        out
    }

    pub(crate) fn finish(&mut self) -> Vec<StreamDelta> {
        let rest = std::mem::take(&mut self.buffer);
        let mut out = Vec::new();
        if let Some(delta) = self.handle_line(rest.trim()) {
            out.push(delta);
        }
        if let Some(delta) = self.flush_data() {
            out.push(delta);
        }
        out
    }

    fn handle_line(&mut self, line: &str) -> Option<StreamDelta> {
        if line.is_empty() {
            // SSE event boundary
            return self.flush_data();
        }
        let data = line.strip_prefix("data:")?.trim();
        self.saw_sse = true;
        if data == "[DONE]" {
            self.done = true;
            self.data_buffer.clear();
            return None;
        }
        if !self.data_buffer.is_empty() {
            self.data_buffer.push('\n');
        }
        self.data_buffer.push_str(data);
        // one event may span several data: lines; emit as soon as the
        // accumulated payload parses instead of waiting for the boundary
        if serde_json::from_str::<Value>(&self.data_buffer).is_ok() {
            self.flush_data()
        } else {
            None
        }
    }

    fn flush_data(&mut self) -> Option<StreamDelta> {
        let data = std::mem::take(&mut self.data_buffer);
        let data = data.trim();
        if data.is_empty() {
            return None;
        }
        if data == "[DONE]" {
            self.done = true;
            return None;
        }
        let value: Value = serde_json::from_str(data).ok()?;
        if let Some(message) = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .filter(|message| !message.trim().is_empty())
        {
            self.error = Some(message.to_string());
            return None;
        }
        let delta = value.pointer("/choices/0/delta")?;
        let content = delta.get("content").map(content_text).unwrap_or_default();
        let reasoning = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if content.is_empty() && reasoning.is_empty() {
            return None;
        }
        Some(StreamDelta { content, reasoning })
    }

    /// True once at least one `data:` line was seen; a provider that ignored
    /// `stream: true` sends a normal JSON body instead.
    pub(crate) fn saw_sse(&self) -> bool {
        self.saw_sse
    }

    pub(crate) fn done(&self) -> bool {
        self.done
    }

    /// The provider's message from a mid-stream error event, if one arrived.
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// Delta content as a plain string: providers send either a string or an
/// array of content parts (`{"type": "text", "text": ...}`).
fn content_text(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_string();
    }
    let Some(parts) = value.as_array() else {
        return String::new();
    };
    parts
        .iter()
        .filter_map(|part| {
            part.as_str()
                .or_else(|| part.get("text").and_then(Value::as_str))
        })
        .collect()
}

/// Decodes UTF-8 that arrives split across arbitrary byte chunks: a partially
/// received multi-byte character waits for the rest instead of becoming `�`.
#[derive(Default)]
pub(crate) struct Utf8StreamDecoder {
    pending: Vec<u8>,
}

impl Utf8StreamDecoder {
    pub(crate) fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            let (valid, invalid) = match std::str::from_utf8(&self.pending) {
                Ok(text) => {
                    out.push_str(text);
                    self.pending.clear();
                    break;
                }
                Err(err) => (err.valid_up_to(), err.error_len()),
            };
            if valid > 0 {
                if let Ok(text) = std::str::from_utf8(&self.pending[..valid]) {
                    out.push_str(text);
                }
                self.pending.drain(..valid);
            }
            match invalid {
                Some(len) => {
                    // Malformed bytes can never become valid: drop them.
                    self.pending.drain(..len.min(self.pending.len()));
                }
                None => break, // incomplete tail: wait for the next chunk
            }
        }
        out
    }

    /// End of stream: any bytes still pending can never complete, so they
    /// surface lossily instead of vanishing.
    pub(crate) fn finish(&mut self) -> String {
        let pending = std::mem::take(&mut self.pending);
        String::from_utf8_lossy(&pending).into_owned()
    }
}

/// Races a JS promise against a timer. The timer is cancelled when the
/// promise wins, so a long stream does not accumulate pending timers.
async fn race_timeout(promise: Promise, timeout_ms: u32) -> Result<JsValue, AiError> {
    let resolve_slot: Rc<RefCell<Option<js_sys::Function>>> = Rc::new(RefCell::new(None));
    let slot = resolve_slot.clone();
    let timeout_promise = Promise::new(&mut move |resolve, _reject| {
        *slot.borrow_mut() = Some(resolve);
    });
    let timeout = resolve_slot.borrow_mut().take().map(|resolve| {
        Timeout::new(timeout_ms, move || {
            let _ = resolve.call0(&JsValue::NULL);
        })
    });

    let pair = Array::new();
    pair.push(&promise);
    pair.push(&timeout_promise);
    let outcome = JsFuture::from(Promise::race(&pair)).await;
    if let Some(timeout) = timeout {
        timeout.cancel();
    }
    let outcome = outcome.map_err(|_| AiError::Network)?;
    if outcome.is_null() || outcome.is_undefined() {
        return Err(AiError::Timeout);
    }
    Ok(outcome)
}

/// Sends a request and keeps the `Response` itself (streaming needs the body
/// stream, not its text). The timeout races a promise because a hung fetch
/// cannot be cancelled from Rust.
async fn send_response(
    request: Request,
    timeout_ms: u32,
) -> Result<gloo_net::http::Response, AiError> {
    let slot: Rc<RefCell<Option<gloo_net::http::Response>>> = Rc::new(RefCell::new(None));
    let slot_in = slot.clone();
    let fetch_promise = future_to_promise(async move {
        match request.send().await {
            Ok(response) => {
                *slot_in.borrow_mut() = Some(response);
                Ok(JsValue::from_bool(true))
            }
            Err(_) => Ok(JsValue::from_bool(false)),
        }
    });
    let outcome = race_timeout(fetch_promise, timeout_ms).await?;
    if outcome.as_bool() == Some(true) {
        slot.borrow_mut().take().ok_or(AiError::Network)
    } else {
        Err(AiError::Network)
    }
}

/// Reads one stream chunk, giving up if the provider goes silent.
async fn read_chunk(reader: &ReadableStreamDefaultReader) -> Result<Option<Vec<u8>>, AiError> {
    let outcome = race_timeout(reader.read(), STREAM_IDLE_TIMEOUT_MS).await?;
    let done = js_sys::Reflect::get(&outcome, &JsValue::from_str("done"))
        .map(|value| value.is_truthy())
        .unwrap_or(true);
    if done {
        return Ok(None);
    }
    let value =
        js_sys::Reflect::get(&outcome, &JsValue::from_str("value")).map_err(|_| AiError::Parse)?;
    Ok(Some(js_sys::Uint8Array::new(&value).to_vec()))
}

/// Chat with token streaming. `on_delta` receives content and reasoning as
/// they arrive; the final content is returned for callers that only need the
/// finished text. Providers that ignore `stream: true` are handled by
/// parsing their buffered JSON reply instead.
pub(crate) async fn chat_stream<F>(
    settings: &Settings,
    system: &str,
    user: &str,
    on_delta: F,
) -> Result<String, AiError>
where
    F: Fn(StreamDelta),
{
    require_key(settings)?;
    require_endpoint(settings)?;
    let key = settings.api_key.trim();
    let mut body = chat_body(&settings.model, system, user);
    body["stream"] = Value::Bool(true);
    let request = Request::post(&endpoint(&settings.base_url, "chat/completions"))
        .header("Content-Type", "application/json")
        .header("Authorization", &format!("Bearer {key}"))
        .body(body.to_string())
        .map_err(|_| AiError::Network)?;
    let response = send_response(request, REQUEST_TIMEOUT_MS).await?;
    if !(200..300).contains(&response.status()) {
        let text = response.text().await.unwrap_or_default();
        return Err(AiError::Status {
            code: response.status(),
            detail: error_detail(&text),
        });
    }
    let Some(stream) = response.body() else {
        let text = response.text().await.unwrap_or_default();
        return parse_chat_content(&text);
    };

    let reader: ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
    let mut parser = SseParser::default();
    let mut decoder = Utf8StreamDecoder::default();
    let mut raw = String::new();
    let mut content = String::new();

    loop {
        match read_chunk(&reader).await {
            Ok(Some(bytes)) => {
                let text = decoder.push(&bytes);
                // the raw body only matters for the non-streaming fallback;
                // accumulating a long SSE stream beside the content wastes memory
                if !parser.saw_sse() {
                    raw.push_str(&text);
                }
                for delta in parser.feed(&text) {
                    content.push_str(&delta.content);
                    on_delta(delta);
                }
                if parser.done() {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                let _ = reader.cancel();
                return Err(error);
            }
        }
    }
    // [DONE] and clean EOF both end the read loop; release the stream either way
    let _ = reader.cancel();
    let tail = decoder.finish();
    if !tail.is_empty() && !parser.saw_sse() {
        raw.push_str(&tail);
    }
    for delta in parser.feed(&tail) {
        content.push_str(&delta.content);
        on_delta(delta);
    }
    for delta in parser.finish() {
        content.push_str(&delta.content);
        on_delta(delta);
    }

    if let Some(message) = parser.error() {
        return Err(AiError::ProviderMessage(message.to_string()));
    }
    if !parser.saw_sse() {
        // The provider ignored `stream: true` and sent a normal completion.
        return parse_chat_content(&raw);
    }
    if content.trim().is_empty() {
        return Err(AiError::Parse);
    }
    Ok(content)
}

pub(crate) async fn fetch_models(settings: &Settings) -> Result<Vec<String>, AiError> {
    require_endpoint(settings)?;
    let mut request = Request::get(&endpoint(&settings.base_url, "models"));
    let key = settings.api_key.trim();
    if !key.is_empty() {
        request = request.header("Authorization", &format!("Bearer {key}"));
    }
    let (status, text) = send(request.send(), REQUEST_TIMEOUT_MS).await?;
    if !(200..300).contains(&status) {
        return Err(AiError::Status {
            code: status,
            detail: error_detail(&text),
        });
    }
    let models = parse_models_list(&text);
    if models.is_empty() {
        return Err(AiError::Parse);
    }
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            api_key: "test-key".to_string(),
            ..Settings::default()
        }
    }

    #[test]
    fn request_guards_fail_before_any_network() {
        let no_key = Settings {
            api_key: String::new(),
            ..Settings::default()
        };
        assert_eq!(require_key(&no_key), Err(AiError::NoKey));

        let no_endpoint = Settings {
            api_key: "test-key".to_string(),
            base_url: "   ".to_string(),
            ..Settings::default()
        };
        assert_eq!(require_endpoint(&no_endpoint), Err(AiError::NoEndpoint));
        assert_eq!(require_key(&no_endpoint), Ok(()));

        let ok = settings();
        assert_eq!(require_key(&ok), Ok(()));
        assert_eq!(require_endpoint(&ok), Ok(()));
        assert!(AiError::NoEndpoint.message().contains("base URL"));
    }

    #[test]
    fn presets_have_usable_defaults() {
        for preset in PRESETS {
            if preset.id != "custom" {
                assert!(preset.base_url.starts_with("https://"));
                assert!(!preset.default_model.is_empty());
            }
        }
        assert_eq!(preset_by_id("openrouter").id, "openrouter");
        assert_eq!(preset_by_id("does-not-exist").id, "custom");
    }

    #[test]
    fn endpoint_joins_and_trims_slashes() {
        assert_eq!(
            endpoint("https://api.example.com/v1/", "chat/completions"),
            "https://api.example.com/v1/chat/completions"
        );
    }

    #[test]
    fn chat_body_carries_model_and_both_messages() {
        let body = chat_body("some/model", "system text", "user text");
        assert_eq!(body["model"], "some/model");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], "system text");
        assert_eq!(body["messages"][1]["role"], "user");
        assert_eq!(body["messages"][1]["content"], "user text");
        assert!(body.get("temperature").is_some());
    }

    #[test]
    fn parse_chat_content_reads_the_first_choice() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"hello there"}}"#;
        // Deliberately truncated body must fail cleanly.
        assert_eq!(parse_chat_content(body), Err(AiError::Parse));

        let body = r#"{"choices":[{"message":{"content":"  hello there  "}}]}"#;
        assert_eq!(parse_chat_content(body), Ok("hello there".to_string()));

        assert_eq!(parse_chat_content("{}"), Err(AiError::Parse));
        assert_eq!(parse_chat_content("not json"), Err(AiError::Parse));
        assert_eq!(
            parse_chat_content(r#"{"choices":[{"message":{"content":""}}]}"#),
            Err(AiError::Parse)
        );
    }

    #[test]
    fn error_detail_prefers_the_provider_message() {
        let body = r#"{"error":{"message":"model not found"}}"#;
        assert_eq!(error_detail(body), "model not found");
        assert_eq!(error_detail(""), "no details provided");
        assert_eq!(error_detail("plain text"), "plain text");
    }

    #[test]
    fn models_list_parses_ids_and_puts_free_first() {
        let body =
            r#"{"data":[{"id":"paid/model-a"},{"id":"free/model-b:free"},{"id":"paid/model-a"}]}"#;
        let models = parse_models_list(body);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0], "free/model-b:free");
        assert!(parse_models_list("garbage").is_empty());
        assert!(parse_models_list(r#"{"data":"nope"}"#).is_empty());
    }

    #[test]
    fn sse_parser_reads_content_and_reasoning_across_split_chunks() {
        let mut parser = SseParser::default();
        assert!(
            parser
                .feed("data: {\"choices\":[{\"delta\":{\"cont")
                .is_empty()
        );
        let deltas = parser.feed(
            "ent\":\"Hello\"}}]}\ndata: {\"choices\":[{\"delta\":{\"reasoning\":\"thinking\"}}]}\n",
        );
        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0].content, "Hello");
        assert_eq!(deltas[1].reasoning, "thinking");
        assert!(parser.saw_sse());
        assert!(!parser.done());

        let mut parser = SseParser::default();
        let deltas =
            parser.feed("data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"why\"}}]}\n");
        assert_eq!(deltas[0].reasoning, "why");

        let mut parser = SseParser::default();
        parser.feed("data: [DONE]\n");
        assert!(parser.saw_sse());
        assert!(parser.done());
    }

    #[test]
    fn sse_parser_ignores_events_without_content_and_keeps_a_partial_tail() {
        let mut parser = SseParser::default();
        assert!(
            parser
                .feed(": keep-alive\ndata: {\"choices\":[{\"delta\":{}}]}\n")
                .is_empty()
        );
        assert!(
            parser
                .feed("data: {\"choices\":[{\"delta\":{\"content\":\"tail\"}}]}")
                .is_empty()
        );
        let tail = parser.finish();
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].content, "tail");
    }

    #[test]
    fn sse_parser_joins_multiline_data_and_surfaces_provider_errors() {
        let mut parser = SseParser::default();
        // one JSON event split over two data: lines, ended by a blank line
        let deltas =
            parser.feed("data: {\"choices\":[{\"delta\":{\"content\":\ndata: \"joined\"}}]}\n\n");
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].content, "joined");

        let mut parser = SseParser::default();
        let deltas = parser.feed("data: {\"error\":{\"message\":\"insufficient credits\"}}\n\n");
        assert!(deltas.is_empty());
        assert_eq!(parser.error(), Some("insufficient credits"));
    }

    #[test]
    fn sse_parser_reads_content_part_arrays() {
        let mut parser = SseParser::default();
        let deltas = parser.feed(
            "data: {\"choices\":[{\"delta\":{\"content\":[{\"type\":\"text\",\"text\":\"ab\"},{\"type\":\"text\",\"text\":\"cd\"}]}}]}\n",
        );
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].content, "abcd");
    }

    #[test]
    fn sse_parser_reports_a_provider_that_ignored_streaming() {
        let mut parser = SseParser::default();
        let raw = r#"{"choices":[{"message":{"content":"plain reply"}}]}"#;
        assert!(parser.feed(raw).is_empty());
        assert!(!parser.saw_sse());
    }

    #[test]
    fn utf8_decoder_waits_for_split_multibyte_characters() {
        let text = "سلام"; // each letter is two UTF-8 bytes
        let bytes = text.as_bytes();
        let mut decoder = Utf8StreamDecoder::default();
        assert_eq!(decoder.push(&bytes[..3]), "س");
        assert_eq!(decoder.push(&bytes[3..]), "لام");
        // Invalid bytes are dropped rather than poisoning the rest.
        let mut decoder = Utf8StreamDecoder::default();
        assert_eq!(decoder.push(&[0xFF, b'o', b'k']), "ok");
        // ASCII arrives unchanged.
        let mut decoder = Utf8StreamDecoder::default();
        assert_eq!(decoder.push(b"hello"), "hello");
    }

    #[test]
    fn error_messages_are_specific() {
        let s = settings();
        assert!(!AiError::NoKey.message().is_empty());
        assert!(
            AiError::Status {
                code: 401,
                detail: "x".into()
            }
            .message()
            .contains("401")
        );
        assert!(
            AiError::Status {
                code: 429,
                detail: "x".into()
            }
            .message()
            .contains("429")
        );
        assert!(
            AiError::Status {
                code: 500,
                detail: "boom".into()
            }
            .message()
            .contains("boom")
        );
        assert_eq!(s.preset, "openrouter");
    }
}
