use crate::domain::{Settings, Story};

pub const STORIES_KEY: &str = "novelist:stories";
pub const SETTINGS_KEY: &str = "novelist:settings";
pub const THEME_KEY: &str = "novelist:theme";

pub fn encode_stories(stories: &[Story]) -> Result<String, serde_json::Error> {
    serde_json::to_string(stories)
}

/// Tolerates missing or corrupt data: a broken payload degrades to an empty
/// library instead of breaking the app on load.
pub fn decode_stories(raw: &str) -> Vec<Story> {
    serde_json::from_str(raw).unwrap_or_default()
}

pub fn encode_settings(settings: &Settings) -> Result<String, serde_json::Error> {
    serde_json::to_string(settings)
}

pub fn decode_settings(raw: Option<&str>) -> Settings {
    raw.and_then(|s| serde_json::from_str(s).ok())
        .map(Settings::sanitized)
        .unwrap_or_default()
}

pub fn decode_theme(raw: Option<&str>) -> String {
    match raw {
        Some("light") => "light".to_string(),
        Some("dark") => "dark".to_string(),
        _ => "system".to_string(),
    }
}

const DRAFT_PREFIX: &str = "novelist:draft:";

pub fn draft_key(story_id: &str) -> String {
    format!("{DRAFT_PREFIX}{story_id}")
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

#[cfg(target_arch = "wasm32")]
pub fn load_stories() -> Vec<Story> {
    storage()
        .and_then(|s| s.get_item(STORIES_KEY).ok().flatten())
        .map(|raw| decode_stories(&raw))
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
pub fn save_stories(stories: &[Story]) -> Result<(), String> {
    let payload = encode_stories(stories).map_err(|e| e.to_string())?;
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(STORIES_KEY, &payload)
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_stories(_stories: &[Story]) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn load_settings() -> Settings {
    decode_settings(
        storage()
            .and_then(|s| s.get_item(SETTINGS_KEY).ok().flatten())
            .as_deref(),
    )
}

#[cfg(target_arch = "wasm32")]
pub fn save_settings(settings: &Settings) -> Result<(), String> {
    let payload = encode_settings(settings).map_err(|e| e.to_string())?;
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(SETTINGS_KEY, &payload)
        .map_err(|e| format!("{e:?}"))
}

#[cfg(target_arch = "wasm32")]
pub fn load_theme() -> String {
    let stored = storage().and_then(|s| s.get_item(THEME_KEY).ok().flatten());
    decode_theme(stored.as_deref())
}

#[cfg(target_arch = "wasm32")]
pub fn save_theme(theme: &str) -> Result<(), String> {
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    storage
        .set_item(THEME_KEY, &decode_theme(Some(theme)))
        .map_err(|e| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_theme() -> String {
    "system".to_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_theme(_theme: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_stories() -> Vec<Story> {
    Vec::new()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_settings() -> Settings {
    Settings::default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_settings(_settings: &Settings) -> Result<(), String> {
    Ok(())
}

/// The paragraph in progress lives next to its story, so a reload mid-sentence
/// does not lose it. An empty draft removes the entry instead of storing it.
#[cfg(target_arch = "wasm32")]
pub fn save_draft(story_id: &str, text: &str) -> Result<(), String> {
    let storage = storage().ok_or_else(|| "Browser storage is unavailable.".to_string())?;
    let key = draft_key(story_id);
    if text.trim().is_empty() {
        storage.remove_item(&key).map_err(|e| format!("{e:?}"))
    } else {
        storage.set_item(&key, text).map_err(|e| format!("{e:?}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_draft(_story_id: &str, _text: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn load_draft(story_id: &str) -> String {
    storage()
        .and_then(|s| s.get_item(&draft_key(story_id)).ok().flatten())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_draft(_story_id: &str) -> String {
    String::new()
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
}
