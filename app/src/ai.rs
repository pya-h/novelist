use crate::domain::Settings;
use gloo_net::http::Request;
use gloo_timers::callback::Timeout;
use js_sys::{Array, Promise};
use serde_json::{Value, json};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

pub const REQUEST_TIMEOUT_MS: u32 = 30_000;

pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
}

pub const PRESETS: [Preset; 4] = [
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

pub fn preset_by_id(id: &str) -> &'static Preset {
    PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[3])
}

#[derive(Clone, PartialEq, Debug)]
pub enum AiError {
    NoKey,
    NoEndpoint,
    Timeout,
    Network,
    Status { code: u16, detail: String },
    Parse,
}

impl AiError {
    pub fn message(&self) -> String {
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
        "temperature": 0.9,
    })
}

pub fn parse_chat_content(body: &str) -> Result<String, AiError> {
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
                body.chars().take(200).collect()
            }
        })
}

pub fn parse_models_list(body: &str) -> Vec<String> {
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

    let timeout_promise = Promise::new(&mut |resolve, _reject| {
        Timeout::new(timeout_ms, move || {
            let _ = resolve.call0(&JsValue::NULL);
        })
        .forget();
    });

    let pair = Array::new();
    pair.push(&fetch_promise);
    pair.push(&timeout_promise);
    let outcome = JsFuture::from(Promise::race(&pair))
        .await
        .map_err(|_| AiError::Network)?;

    if outcome.is_null() || outcome.is_undefined() {
        return Err(AiError::Timeout);
    }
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

pub async fn chat(settings: &Settings, system: &str, user: &str) -> Result<String, AiError> {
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

pub async fn fetch_models(settings: &Settings) -> Result<Vec<String>, AiError> {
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
