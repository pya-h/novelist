use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug, Default)]
pub(crate) struct StoryInfo {
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) author: String,
    pub(crate) genre: String,
    pub(crate) premise: String,
    pub(crate) characters: Vec<String>,
    pub(crate) tone: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub(crate) struct Story {
    pub(crate) id: String,
    pub(crate) info: StoryInfo,
    pub(crate) paragraphs: Vec<String>,
    pub(crate) summary: String,
    /// Paragraph count at the last summary refresh attempt; `0` before any attempt.
    #[serde(default)]
    pub(crate) summary_at: usize,
    /// Saved snippets for later insertion, separate from the in-progress composer draft.
    #[serde(default)]
    pub(crate) drafts: Vec<String>,
    pub(crate) created_at: f64,
    pub(crate) updated_at: f64,
}

impl Story {
    pub(crate) fn new(info: StoryInfo, now_ms: f64) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(1);
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        // the per-session serial alone would repeat a same-millisecond id after
        // a reload; a random hasher key makes collisions unrelated to the clock
        let bits = RandomState::new().hash_one(0u8);
        Self {
            id: format!("story-{}-{serial}-{bits:08x}", now_ms as u64),
            info,
            paragraphs: Vec::new(),
            summary: String::new(),
            summary_at: 0,
            drafts: Vec::new(),
            created_at: now_ms,
            updated_at: now_ms,
        }
    }

    pub(crate) fn word_count(&self) -> usize {
        self.paragraphs
            .iter()
            .flat_map(|p| p.split_whitespace())
            .count()
    }

    pub(crate) fn touch(&mut self, now_ms: f64) {
        self.updated_at = now_ms;
    }
}

/// The largest suggestion count the settings UI offers; the offline engine is
/// guaranteed to fill it, so the writer can always ask for the maximum.
pub(crate) const MAX_SUGGESTIONS: usize = 8;
pub(crate) const MIN_SUGGESTIONS: usize = 1;

pub(crate) fn clamp_suggestions(count: usize) -> usize {
    count.clamp(MIN_SUGGESTIONS, MAX_SUGGESTIONS)
}

/// Step offered by the word-range inputs in Settings and the writer tools.
pub(crate) const WORD_STEP: u32 = 10;

pub(crate) const DEFAULT_MIN_WORDS: u32 = 100;
pub(crate) const DEFAULT_MAX_WORDS: u32 = 200;
pub(crate) const MIN_WORDS_FLOOR: u32 = 20;
pub(crate) const MIN_WORDS_CEIL: u32 = 400;
pub(crate) const MAX_WORDS_CEIL: u32 = 600;
/// The longest option must stay usable even at the shortest floor.
pub(crate) const MIN_WORD_RANGE_GAP: u32 = 20;

/// Writing styles offered for AI suggestions, as `(id, label)`.
pub(crate) const STYLES: [(&str, &str); 5] = [
    ("match", "Match the book"),
    ("formal", "Formal"),
    ("conversational", "Conversational"),
    ("poetic", "Poetic"),
    ("terse", "Terse"),
];

pub(crate) fn style_label(id: &str) -> &'static str {
    STYLES
        .iter()
        .find(|(style, _)| *style == id)
        .map(|(_, label)| *label)
        .unwrap_or(STYLES[0].1)
}

pub(crate) fn sanitize_style(id: &str) -> String {
    let normalized = id.trim().to_lowercase();
    STYLES
        .iter()
        .find(|(style, _)| *style == normalized)
        .map(|(style, _)| (*style).to_string())
        .unwrap_or_else(|| STYLES[0].0.to_string())
}

fn default_min_words() -> u32 {
    DEFAULT_MIN_WORDS
}

fn default_max_words() -> u32 {
    DEFAULT_MAX_WORDS
}

fn default_style() -> String {
    STYLES[0].0.to_string()
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub(crate) struct Settings {
    pub(crate) preset: String,
    pub(crate) base_url: String,
    pub(crate) api_key: String,
    pub(crate) model: String,
    pub(crate) num_suggestions: usize,
    /// The shortest suggestion the AI is asked for.
    #[serde(default = "default_min_words")]
    pub(crate) min_words: u32,
    /// The longest suggestion the AI is asked for.
    #[serde(default = "default_max_words")]
    pub(crate) max_words: u32,
    /// One of `STYLES`; tunes the voice the AI writes in.
    #[serde(default = "default_style")]
    pub(crate) style: String,
}

impl Settings {
    /// A stored payload may predate a bound or be hand-edited; only the range
    /// the UI offers is meaningful everywhere else.
    pub(crate) fn sanitized(mut self) -> Self {
        self.num_suggestions = clamp_suggestions(self.num_suggestions);
        self.style = sanitize_style(&self.style);
        self.min_words = self.min_words.clamp(MIN_WORDS_FLOOR, MIN_WORDS_CEIL);
        self.max_words = self
            .max_words
            .clamp(MIN_WORDS_FLOOR + MIN_WORD_RANGE_GAP, MAX_WORDS_CEIL);
        if self.max_words < self.min_words {
            self.max_words = self.min_words;
        }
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
            min_words: DEFAULT_MIN_WORDS,
            max_words: DEFAULT_MAX_WORDS,
            style: STYLES[0].0.to_string(),
        }
    }
}

/// Reading preferences, applied to the document root as `data-*` attributes.
/// Kept separate from `Settings` because they are purely visual and change
/// instantly, mid-writing, without touching provider configuration.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub(crate) struct Appearance {
    /// `sm` | `md` | `lg` | `xl`
    pub(crate) font_size: String,
    /// `serif` | `sans`
    pub(crate) font_family: String,
    /// `compact` | `normal` | `airy`
    pub(crate) line_height: String,
    /// `narrow` | `normal` | `wide`
    pub(crate) reading_width: String,
}

pub(crate) const FONT_SIZES: [&str; 4] = ["sm", "md", "lg", "xl"];
pub(crate) const FONT_FAMILIES: [&str; 2] = ["serif", "sans"];
pub(crate) const LINE_HEIGHTS: [&str; 3] = ["compact", "normal", "airy"];
pub(crate) const READING_WIDTHS: [&str; 3] = ["narrow", "normal", "wide"];

impl Appearance {
    pub(crate) fn sanitized(mut self) -> Self {
        self.font_size = sanitize_choice(&self.font_size, &FONT_SIZES, "md");
        self.font_family = sanitize_choice(&self.font_family, &FONT_FAMILIES, "serif");
        self.line_height = sanitize_choice(&self.line_height, &LINE_HEIGHTS, "normal");
        self.reading_width = sanitize_choice(&self.reading_width, &READING_WIDTHS, "normal");
        self
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            font_size: "md".to_string(),
            font_family: "serif".to_string(),
            line_height: "normal".to_string(),
            reading_width: "normal".to_string(),
        }
    }
}

fn sanitize_choice(value: &str, allowed: &[&str], fallback: &str) -> String {
    if allowed.contains(&value.trim()) {
        value.trim().to_string()
    } else {
        fallback.to_string()
    }
}

/// Best-effort writing direction for a paragraph: the first strong character
/// decides. Latin, Cyrillic, CJK and other left-to-right scripts win for
/// `ltr`; Arabic-script letters (Persian, Urdu, Arabic) and Arabic-Indic
/// digits win for `rtl`. Punctuation, symbols and ASCII digits are skipped
/// because they carry no direction on their own.
pub(crate) fn text_direction(text: &str) -> &'static str {
    // Arabic-Indic digits are weak-direction like ASCII digits: they only
    // decide when no strong character follows them.
    let mut saw_arabic_digit = false;
    for ch in text.chars() {
        if is_arabic_digit(ch) {
            saw_arabic_digit = true;
            continue;
        }
        if ch.is_ascii_digit() {
            continue;
        }
        if ch.is_alphabetic() {
            return if is_rtl_char(ch) { "rtl" } else { "ltr" };
        }
        // whitespace, punctuation and symbols: no direction signal
    }
    if saw_arabic_digit { "rtl" } else { "ltr" }
}

fn is_arabic_digit(ch: char) -> bool {
    matches!(ch, '\u{0660}'..='\u{0669}' | '\u{06F0}'..='\u{06F9}')
}

fn is_rtl_char(ch: char) -> bool {
    // ranges hold right-to-left blocks only; the supplementary blocks also
    // contain left-to-right scripts, so they are listed block by block
    matches!(ch as u32,
        0x0590..=0x08FF     // Hebrew, Arabic, Syriac, Thaana, NKo, Samaritan, Mandaic and supplements
        | 0xFB1D..=0xFDFF   // Hebrew and Arabic presentation forms
        | 0xFE70..=0xFEFF   // Arabic presentation forms-B
        | 0x10840..=0x108AF // Imperial Aramaic, Palmyrene, Nabataean
        | 0x108E0..=0x108FF // Hatran
        | 0x10900..=0x1091F // Phoenician
        | 0x10A00..=0x10A5F // Kharoshthi, Old South Arabian
        | 0x10B60..=0x10B7F // Pahlavi
        | 0x10C80..=0x10CFF // Old Hungarian
        | 0x10D00..=0x10D8F // Hanifi Rohingya
        | 0x10E80..=0x10EBF // Yezidi
        | 0x10F00..=0x10F2F // Old Persian
        | 0x1E900..=0x1E95F // Adlam
    )
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn now_ms() -> f64 {
    js_sys::Date::now()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Formats how long ago the story was edited, for library cards.
pub(crate) fn format_updated(now_ms: f64, updated_ms: f64) -> String {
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
                author: String::new(),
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
        assert!(story.info.author.is_empty());
        assert!(story.drafts.is_empty());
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

    #[test]
    fn legacy_settings_payload_keeps_the_new_fields_at_defaults() {
        // Shape stored before writing options existed: must still load the key.
        let raw = r#"{"preset":"groq","base_url":"https://x","api_key":"secret","model":"m","num_suggestions":2}"#;
        let settings: Settings = serde_json::from_str(raw).expect("legacy settings");
        assert_eq!(settings.api_key, "secret");
        assert_eq!(settings.min_words, DEFAULT_MIN_WORDS);
        assert_eq!(settings.max_words, DEFAULT_MAX_WORDS);
        assert_eq!(settings.style, "match");
    }

    #[test]
    fn writing_options_are_sanitized() {
        let messy = Settings {
            min_words: 1,
            max_words: 9_999,
            style: "  Poetic ".to_string(),
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(messy.min_words, MIN_WORDS_FLOOR);
        assert_eq!(messy.max_words, MAX_WORDS_CEIL);
        assert_eq!(messy.style, "poetic");

        // An inverted range collapses to the minimum instead of asking for
        // an impossible paragraph.
        let inverted = Settings {
            min_words: 300,
            max_words: 100,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(inverted.max_words, inverted.min_words);

        assert_eq!(sanitize_style("nope"), "match");
        assert_eq!(style_label("terse"), "Terse");
        assert_eq!(style_label("nope"), "Match the book");
    }

    #[test]
    fn appearance_is_sanitized_and_roundtrips() {
        let appearance = Appearance {
            font_size: "xl".to_string(),
            font_family: "sans".to_string(),
            line_height: "airy".to_string(),
            reading_width: "narrow".to_string(),
        };
        let json = serde_json::to_string(&appearance).expect("serialize");
        let back: Appearance = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, appearance);

        let broken = Appearance {
            font_size: "huge".to_string(),
            font_family: "".to_string(),
            line_height: "loose".to_string(),
            reading_width: "tiny".to_string(),
        }
        .sanitized();
        assert_eq!(
            broken,
            Appearance {
                font_size: "md".to_string(),
                font_family: "serif".to_string(),
                line_height: "normal".to_string(),
                reading_width: "normal".to_string(),
            }
        );
    }

    #[test]
    fn text_direction_follows_the_first_strong_character() {
        assert_eq!(text_direction("The lantern flickered."), "ltr");
        assert_eq!(text_direction("سلام دنیا"), "rtl");
        assert_eq!(text_direction("مرحبا بالعالم"), "rtl");
        assert_eq!(text_direction("שלום עולם"), "rtl");
        // Leading punctuation and digits are not direction signals.
        assert_eq!(text_direction("«سلام»"), "rtl");
        assert_eq!(text_direction("123 سلام"), "rtl");
        assert_eq!(text_direction("42 The answer."), "ltr");
        // Arabic-Indic and Persian digits count as RTL on their own…
        assert_eq!(text_direction("۱۲۳"), "rtl");
        assert_eq!(text_direction("١٢٣"), "rtl");
        // …but they are weak: a strong letter after them decides instead.
        assert_eq!(text_direction("۱۲۳ hello"), "ltr");
        assert_eq!(text_direction("123 سلام"), "rtl");
        // Empty or directionless text defaults to LTR.
        assert_eq!(text_direction(""), "ltr");
        assert_eq!(text_direction("… !?"), "ltr");
        // A Latin first word wins even in a mixed paragraph.
        assert_eq!(text_direction("Hello سلام"), "ltr");
    }
}
