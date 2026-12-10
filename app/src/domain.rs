use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug, Default)]
pub struct StoryInfo {
    pub title: String,
    pub genre: String,
    pub premise: String,
    pub characters: Vec<String>,
    pub tone: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Story {
    pub id: String,
    pub info: StoryInfo,
    pub paragraphs: Vec<String>,
    pub summary: String,
    /// Paragraph count at the last summary refresh attempt; `0` before any attempt.
    #[serde(default)]
    pub summary_at: usize,
    pub created_at: f64,
    pub updated_at: f64,
}

impl Story {
    pub fn new(info: StoryInfo, now_ms: f64) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(1);
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        Self {
            id: format!("story-{}-{serial}", now_ms as u64),
            info,
            paragraphs: Vec::new(),
            summary: String::new(),
            summary_at: 0,
            created_at: now_ms,
            updated_at: now_ms,
        }
    }

    pub fn word_count(&self) -> usize {
        self.paragraphs
            .iter()
            .flat_map(|p| p.split_whitespace())
            .count()
    }

    pub fn touch(&mut self, now_ms: f64) {
        self.updated_at = now_ms;
    }
}

/// The largest suggestion count the settings UI offers; the offline engine is
/// guaranteed to fill it, so the writer can always ask for the maximum.
pub const MAX_SUGGESTIONS: usize = 8;

pub fn clamp_suggestions(count: usize) -> usize {
    count.clamp(1, MAX_SUGGESTIONS)
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Settings {
    pub preset: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub num_suggestions: usize,
}

impl Settings {
    /// A stored payload may predate a bound or be hand-edited; only the range
    /// the UI offers is meaningful everywhere else.
    pub fn sanitized(mut self) -> Self {
        self.num_suggestions = clamp_suggestions(self.num_suggestions);
        self
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            preset: "openrouter".to_string(),
            base_url: "https://openrouter.ai/api/v1".to_string(),
            api_key: String::new(),
            model: "openrouter/free".to_string(),
            num_suggestions: 3,
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub fn now_ms() -> f64 {
    js_sys::Date::now()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Formats how long ago the story was edited, for library cards.
pub fn format_updated(now_ms: f64, updated_ms: f64) -> String {
    let seconds = (now_ms - updated_ms).max(0.0) as u64 / 1000;
    match seconds {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_story() -> Story {
        Story::new(
            StoryInfo {
                title: "The Locked Room".to_string(),
                genre: "Mystery".to_string(),
                premise: "A detective investigates a room nobody entered.".to_string(),
                characters: vec!["Mara".to_string(), "Ives".to_string()],
                tone: "Dark".to_string(),
            },
            1_700_000_000_000.0,
        )
    }

    #[test]
    fn story_serde_roundtrip() {
        let story = sample_story();
        let json = serde_json::to_string(&story).expect("serialize");
        let back: Story = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(story, back);
    }

    #[test]
    fn settings_serde_roundtrip_and_default() {
        let settings = Settings::default();
        let json = serde_json::to_string(&settings).expect("serialize");
        let back: Settings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(settings, back);
        assert_eq!(back.preset, "openrouter");
        assert_eq!(back.model, "openrouter/free");
        assert!(back.api_key.is_empty());
    }

    #[test]
    fn word_count_counts_whitespace_tokens() {
        let mut story = sample_story();
        assert_eq!(story.word_count(), 0);
        story.paragraphs = vec!["one two  three".to_string(), "four".to_string()];
        assert_eq!(story.word_count(), 4);
    }

    #[test]
    fn ids_are_unique() {
        let a = sample_story();
        let b = sample_story();
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn touch_updates_timestamp_only() {
        let mut story = sample_story();
        let before = story.created_at;
        story.touch(before + 5_000.0);
        assert_eq!(story.created_at, before);
        assert_eq!(story.updated_at, before + 5_000.0);
    }

    #[test]
    fn stories_without_the_summary_field_still_deserialize() {
        // Payload shape from before the rolling summary existed.
        let legacy = r#"{
            "id": "story-1-1",
            "info": {"title":"","genre":"","premise":"","characters":[],"tone":""},
            "paragraphs": ["text"],
            "summary": "",
            "created_at": 1.0,
            "updated_at": 2.0
        }"#;
        let story: Story = serde_json::from_str(legacy).expect("legacy payload");
        assert_eq!(story.summary_at, 0);
        assert_eq!(story.paragraphs, vec!["text".to_string()]);
    }

    #[test]
    fn suggestion_count_is_clamped_to_the_ui_range() {
        assert_eq!(clamp_suggestions(0), 1);
        assert_eq!(clamp_suggestions(1), 1);
        assert_eq!(clamp_suggestions(3), 3);
        assert_eq!(clamp_suggestions(MAX_SUGGESTIONS), MAX_SUGGESTIONS);
        assert_eq!(clamp_suggestions(999), MAX_SUGGESTIONS);
        assert_eq!(Settings::default().sanitized().num_suggestions, 3);
        let huge = Settings {
            num_suggestions: 999,
            ..Settings::default()
        };
        assert_eq!(huge.sanitized().num_suggestions, MAX_SUGGESTIONS);
    }

    #[test]
    fn format_updated_boundaries() {
        let now = 1_700_000_000_000.0;
        assert_eq!(format_updated(now, now), "just now");
        assert_eq!(format_updated(now, now - 300_000.0), "5 min ago");
        assert_eq!(format_updated(now, now - 7_200_000.0), "2 h ago");
        assert_eq!(format_updated(now, now - 172_800_000.0), "2 d ago");
        // Clock skew must not produce negative-looking values.
        assert_eq!(format_updated(now, now + 60_000.0), "just now");
    }
}
