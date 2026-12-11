use crate::domain::{Appearance, Settings, Story};
use serde::{Deserialize, Serialize};

pub(crate) const STORIES_KEY: &str = "novelist:stories";
/// A stories payload that fails to decode is copied here before any write can
/// replace the library, so a recoverable novel is never silently overwritten.
pub(crate) const CORRUPT_STORIES_BACKUP_KEY: &str = "novelist:stories:corrupt-backup";
pub(crate) const SETTINGS_KEY: &str = "novelist:settings";
pub(crate) const THEME_KEY: &str = "novelist:theme";
pub(crate) const APPEARANCE_KEY: &str = "novelist:appearance";
pub(crate) const MODELS_CACHE_PREFIX: &str = "novelist:models:";

pub(crate) fn encode_stories(stories: &[Story]) -> Result<String, serde_json::Error> {
    serde_json::to_string(stories)
}

/// Tolerates missing or corrupt data. One story that no longer matches the
/// schema must not poison the whole library, so a failed whole-array decode
/// falls back to salvaging the stories that still parse.
pub(crate) fn decode_stories(raw: &str) -> Vec<Story> {
    if let Ok(stories) = serde_json::from_str::<Vec<Story>>(raw) {
        return stories;
    }
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| serde_json::from_value::<Story>(item.clone()).ok())
        .collect()
}

/// Whether a raw stories payload decodes as a whole array.
pub(crate) fn stories_payload_is_intact(raw: &str) -> bool {
    serde_json::from_str::<Vec<Story>>(raw).is_ok()
}

pub(crate) fn encode_settings(settings: &Settings) -> Result<String, serde_json::Error> {
    serde_json::to_string(settings)
}

pub(crate) fn decode_settings(raw: Option<&str>) -> Settings {
    raw.and_then(|s| serde_json::from_str(s).ok())
        .map(Settings::sanitized)
        .unwrap_or_default()
}

pub(crate) fn decode_theme(raw: Option<&str>) -> String {
    match raw {
        Some("light") => "light".to_string(),
        Some("dark") => "dark".to_string(),
        _ => "system".to_string(),
    }
}

pub(crate) fn encode_appearance(appearance: &Appearance) -> Result<String, serde_json::Error> {
    serde_json::to_string(appearance)
}

pub(crate) fn decode_appearance(raw: Option<&str>) -> Appearance {
    raw.and_then(|s| serde_json::from_str(s).ok())
        .map(Appearance::sanitized)
        .unwrap_or_default()
}

/// A provider's model list, cached so re-opening Settings does not require a
/// network round-trip every time.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub(crate) struct ModelCache {
    pub(crate) fetched_at: f64,
    pub(crate) models: Vec<String>,
}

pub(crate) fn models_cache_key(base_url: &str) -> String {
    format!(
        "{MODELS_CACHE_PREFIX}{}",
        base_url.trim().trim_end_matches('/')
    )
}

pub(crate) fn encode_models_cache(cache: &ModelCache) -> Result<String, serde_json::Error> {
    serde_json::to_string(cache)
}

pub(crate) fn decode_models_cache(raw: Option<&str>) -> Option<ModelCache> {
    let cache: ModelCache = raw.and_then(|s| serde_json::from_str(s).ok())?;
    if cache.models.is_empty() {
        None
    } else {
        Some(cache)
    }
}

const DRAFT_PREFIX: &str = "novelist:draft:";

pub(crate) fn draft_key(story_id: &str) -> String {
    format!("{DRAFT_PREFIX}{story_id}")
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn load_stories() -> Vec<Story> {
    let Some(storage) = storage() else {
        return Vec::new();
    };
    let Some(raw) = storage.get_item(STORIES_KEY).ok().flatten() else {
        return Vec::new();
    };
    // Preserve a payload that does not decode whole before the first autosave
    // can write the salvaged subset over it.
    if !stories_payload_is_intact(&raw)
        && storage
            .get_item(CORRUPT_STORIES_BACKUP_KEY)
            .ok()
            .flatten()
            .is_none()
    {
        let _ = storage.set_item(CORRUPT_STORIES_BACKUP_KEY, &raw);
    }
    decode_stories(&raw)
}

/// The raw payload quarantined at load, when the stored library did not
/// decode whole; the app surfaces this instead of an empty library.
#[cfg(target_arch = "wasm32")]
pub(crate) fn quarantined_stories_payload() -> Option<String> {
    storage().and_then(|s| {
        s.get_item(CORRUPT_STORIES_BACKUP_KEY)
            .ok()
            .flatten()
            .filter(|raw| !raw.trim().is_empty())
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn quarantined_stories_payload() -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_stories(stories: &[Story]) -> Result<(), String> {
    let payload = encode_stories(stories).map_err(|e| e.to_string())?;
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(STORIES_KEY, &payload)
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_stories(_stories: &[Story]) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn load_settings() -> Settings {
    decode_settings(
        storage()
            .and_then(|s| s.get_item(SETTINGS_KEY).ok().flatten())
            .as_deref(),
    )
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_settings(settings: &Settings) -> Result<(), String> {
    let payload = encode_settings(settings).map_err(|e| e.to_string())?;
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(SETTINGS_KEY, &payload)
        .map_err(|e| format!("{e:?}"))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn load_theme() -> String {
    let stored = storage().and_then(|s| s.get_item(THEME_KEY).ok().flatten());
    decode_theme(stored.as_deref())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_theme(theme: &str) -> Result<(), String> {
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(THEME_KEY, &decode_theme(Some(theme)))
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_theme() -> String {
    "system".to_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_theme(_theme: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn load_appearance() -> Appearance {
    decode_appearance(
        storage()
            .and_then(|s| s.get_item(APPEARANCE_KEY).ok().flatten())
            .as_deref(),
    )
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_appearance(appearance: &Appearance) -> Result<(), String> {
    let payload = encode_appearance(appearance).map_err(|e| e.to_string())?;
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(APPEARANCE_KEY, &payload)
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_appearance() -> Appearance {
    Appearance::default()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_appearance(_appearance: &Appearance) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn load_models_cache(base_url: &str) -> Option<ModelCache> {
    storage()
        .and_then(|s| s.get_item(&models_cache_key(base_url)).ok().flatten())
        .and_then(|raw| decode_models_cache(Some(&raw)))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_models_cache(base_url: &str, cache: &ModelCache) -> Result<(), String> {
    let payload = encode_models_cache(cache).map_err(|e| e.to_string())?;
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(&models_cache_key(base_url), &payload)
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_models_cache(_base_url: &str) -> Option<ModelCache> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_models_cache(_base_url: &str, _cache: &ModelCache) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_stories() -> Vec<Story> {
    Vec::new()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_settings() -> Settings {
    Settings::default()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_settings(_settings: &Settings) -> Result<(), String> {
    Ok(())
}

/// The paragraph in progress lives next to its story, so a reload mid-sentence
/// does not lose it. An empty draft removes the entry instead of storing it.
#[cfg(target_arch = "wasm32")]
pub(crate) fn save_draft(story_id: &str, text: &str) -> Result<(), String> {
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    let key = draft_key(story_id);
    if text.trim().is_empty() {
        storage.remove_item(&key).map_err(|e| format!("{e:?}"))
    } else {
        storage.set_item(&key, text).map_err(|e| format!("{e:?}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_draft(_story_id: &str, _text: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn load_draft(story_id: &str) -> String {
    storage()
        .and_then(|s| s.get_item(&draft_key(story_id)).ok().flatten())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_draft(_story_id: &str) -> String {
    String::new()
}

const EDIT_PREFIX: &str = "novelist:edit:";

pub(crate) fn edit_key(story_id: &str) -> String {
    format!("{EDIT_PREFIX}{story_id}")
}

/// An in-flight paragraph edit. Persisted so a reload mid-edit restores the
/// edit (and the text that was in progress before it) instead of silently
/// turning the next submit into a duplicate paragraph.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub(crate) struct EditState {
    pub(crate) index: usize,
    pub(crate) before: String,
}

pub(crate) fn encode_edit_state(state: &EditState) -> Result<String, serde_json::Error> {
    serde_json::to_string(state)
}

pub(crate) fn decode_edit_state(raw: Option<&str>) -> Option<EditState> {
    raw.and_then(|s| serde_json::from_str(s).ok())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_edit_state(story_id: &str, state: &EditState) -> Result<(), String> {
    let payload = encode_edit_state(state).map_err(|e| e.to_string())?;
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(&edit_key(story_id), &payload)
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_edit_state(_story_id: &str, _state: &EditState) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn clear_edit_state(story_id: &str) -> Result<(), String> {
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .remove_item(&edit_key(story_id))
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clear_edit_state(_story_id: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn load_edit_state(story_id: &str) -> Option<EditState> {
    decode_edit_state(
        storage()
            .and_then(|s| s.get_item(&edit_key(story_id)).ok().flatten())
            .as_deref(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_edit_state(_story_id: &str) -> Option<EditState> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::StoryInfo;

    fn sample_stories() -> Vec<Story> {
        vec![
            Story::new(
                StoryInfo {
                    title: "A".to_string(),
                    ..StoryInfo::default()
                },
                1.0,
            ),
            Story::new(
                StoryInfo {
                    title: "B".to_string(),
                    ..StoryInfo::default()
                },
                2.0,
            ),
        ]
    }

    #[test]
    fn stories_roundtrip() {
        let stories = sample_stories();
        let encoded = encode_stories(&stories).expect("serialize");
        assert_eq!(decode_stories(&encoded), stories);
    }

    #[test]
    fn corrupt_payload_degrades_to_empty() {
        assert!(decode_stories("").is_empty());
        assert!(decode_stories("not json").is_empty());
        assert!(decode_stories("{\"oops\":1}").is_empty());
    }

    #[test]
    fn one_broken_story_does_not_poison_the_library() {
        let stories = sample_stories();
        let mut items: Vec<serde_json::Value> = stories
            .iter()
            .map(|s| serde_json::to_value(s).expect("serialize"))
            .collect();
        items.push(serde_json::json!({"id": 42, "nope": true}));
        let raw = serde_json::Value::Array(items).to_string();
        assert!(!stories_payload_is_intact(&raw));
        assert_eq!(decode_stories(&raw), stories);
    }

    #[test]
    fn edit_state_roundtrips_and_keys_are_namespaced() {
        let state = EditState {
            index: 3,
            before: "half a sentence".to_string(),
        };
        let encoded = encode_edit_state(&state).expect("serialize");
        assert_eq!(decode_edit_state(Some(&encoded)), Some(state));
        assert_eq!(decode_edit_state(None), None);
        assert_eq!(decode_edit_state(Some("garbage")), None);
        assert!(edit_key("story-1").starts_with("novelist:edit:"));
    }

    #[test]
    fn settings_fall_back_to_default() {
        assert_eq!(decode_settings(None), Settings::default());
        assert_eq!(decode_settings(Some("garbage")), Settings::default());
        let custom = Settings {
            preset: "groq".to_string(),
            ..Settings::default()
        };
        let encoded = encode_settings(&custom).expect("serialize");
        assert_eq!(decode_settings(Some(&encoded)), custom);
    }

    #[test]
    fn keys_are_namespaced() {
        assert!(STORIES_KEY.starts_with("novelist:"));
        assert!(SETTINGS_KEY.starts_with("novelist:"));
        assert!(THEME_KEY.starts_with("novelist:"));
        assert_ne!(STORIES_KEY, SETTINGS_KEY);
    }

    #[test]
    fn theme_only_accepts_supported_modes() {
        assert_eq!(decode_theme(None), "system");
        assert_eq!(decode_theme(Some("light")), "light");
        assert_eq!(decode_theme(Some("dark")), "dark");
        assert_eq!(decode_theme(Some("sepia")), "system");
    }

    #[test]
    fn stored_settings_are_sanitized_on_load() {
        let raw = r#"{"preset":"groq","base_url":"https://x","api_key":"k","model":"m","num_suggestions":999}"#;
        assert_eq!(
            decode_settings(Some(raw)).num_suggestions,
            crate::domain::MAX_SUGGESTIONS
        );
        let zero = raw.replace("999", "0");
        assert_eq!(decode_settings(Some(&zero)).num_suggestions, 1);
    }

    #[test]
    fn draft_keys_are_namespaced_per_story() {
        let key = draft_key("story-1-1");
        assert!(key.starts_with("novelist:draft:"));
        assert!(key.ends_with("story-1-1"));
        assert_ne!(draft_key("a"), draft_key("b"));
        assert_ne!(draft_key("a"), STORIES_KEY);
    }

    #[test]
    fn host_draft_access_is_a_no_op() {
        assert_eq!(load_draft("story-1-1"), "");
        save_draft("story-1-1", "half a paragraph").expect("host draft no-op");
    }

    #[test]
    fn host_load_returns_empty_library() {
        assert!(load_stories().is_empty());
        assert_eq!(load_settings(), Settings::default());
    }

    #[test]
    fn appearance_roundtrips_and_falls_back() {
        assert_eq!(decode_appearance(None), Appearance::default());
        assert_eq!(decode_appearance(Some("garbage")), Appearance::default());
        let custom = Appearance {
            font_size: "xl".to_string(),
            font_family: "sans".to_string(),
            ..Appearance::default()
        };
        let encoded = encode_appearance(&custom).expect("serialize");
        assert_eq!(decode_appearance(Some(&encoded)), custom);
        // Unknown values are normalized on the way in.
        let raw = r#"{"font_size":"huge","font_family":"sans","line_height":"airy","reading_width":"wide"}"#;
        let decoded = decode_appearance(Some(raw));
        assert_eq!(decoded.font_size, "md");
        assert_eq!(decoded.line_height, "airy");
    }

    #[test]
    fn model_cache_is_keyed_by_endpoint_and_rejects_empty_lists() {
        let a = models_cache_key("https://api.example.com/v1");
        let b = models_cache_key("https://api.example.com/v2");
        assert!(a.starts_with(MODELS_CACHE_PREFIX));
        assert_ne!(a, b);
        assert_eq!(a, models_cache_key("  https://api.example.com/v1  "));

        let cache = ModelCache {
            fetched_at: 5.0,
            models: vec!["m1".to_string(), "m2".to_string()],
        };
        let encoded = encode_models_cache(&cache).expect("serialize");
        assert_eq!(decode_models_cache(Some(&encoded)), Some(cache));
        assert_eq!(decode_models_cache(None), None);
        assert_eq!(decode_models_cache(Some("garbage")), None);
        let empty = r#"{"fetched_at":1.0,"models":[]}"#;
        assert_eq!(decode_models_cache(Some(empty)), None);
    }

    #[test]
    fn host_appearance_and_model_cache_are_no_ops() {
        assert_eq!(load_appearance(), Appearance::default());
        save_appearance(&Appearance::default()).expect("host appearance no-op");
        assert_eq!(load_models_cache("https://x"), None);
        let cache = ModelCache {
            fetched_at: 1.0,
            models: vec!["m".to_string()],
        };
        save_models_cache("https://x", &cache).expect("host cache no-op");
    }
}
