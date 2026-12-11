use crate::domain::{Settings, StoryInfo};

/// Char budget for the story text inside a prompt. 16 000 chars ≈ 4 k tokens,
/// safely below every preset's context window.
pub(crate) const CONTEXT_CHAR_LIMIT: usize = 16_000;
const OPENING_PARAGRAPHS: usize = 2;
const CLOSING_PARAGRAPHS: usize = 3;
const OPENING_TAG: &str = "[Opening]\n";
const SUMMARY_TAG: &str = "[Story summary so far]\n";
const RECENT_TAG: &str = "[Most recent]\n";
/// The "continue from here" echo is bounded so one pasted chapter cannot
/// double the prompt after the story text was already compressed.
pub(crate) const LAST_PARAGRAPH_ECHO_LIMIT: usize = 4_000;

pub(crate) fn build_system_prompt() -> &'static str {
    "You are an experienced novelist's editor. You continue a story the author is \
     writing, one paragraph at a time. You respect everything already established: \
     character names and traits, facts, plot, genre and tone. You never repeat \
     wording from the existing text and you never summarize or comment on the story."
}

/// Compresses the story text to fit `limit`: the full text while it fits, and
/// otherwise the most recent paragraphs, the rolling summary and the opening
/// paragraphs — each section is only added while room remains, so the result
/// never exceeds `limit`. The newest text wins the budget, because that is
/// what the continuation has to follow.
pub(crate) fn story_text(summary: &str, paragraphs: &[String], limit: usize) -> String {
    let full = paragraphs.join("\n\n");
    if full.chars().count() <= limit {
        return full;
    }

    let mut recent: Vec<&str> = Vec::new();
    // each paragraph is charged with the "\n\n" that follows it, so the
    // accounting can only over-estimate — never let a section slip past `limit`
    let mut used = RECENT_TAG.chars().count();
    for paragraph in paragraphs.iter().rev().take(CLOSING_PARAGRAPHS) {
        let cost = paragraph.chars().count() + 2;
        if used + cost > limit {
            break;
        }
        used += cost;
        recent.push(paragraph);
    }
    if recent.is_empty() {
        // a single paragraph bigger than the whole budget keeps only its tail:
        // the newest words are the ones a continuation follows
        let last = paragraphs.last().map(String::as_str).unwrap_or("");
        let skipped = last.chars().count().saturating_sub(limit);
        return last.chars().skip(skipped).collect();
    }
    recent.reverse();

    let summary = summary.trim();
    let mut with_summary = false;
    if !summary.is_empty() {
        // the leading 2 is the blank line joining this section to the previous
        let cost = 2 + SUMMARY_TAG.chars().count() + summary.chars().count() + 2;
        if used + cost <= limit {
            used += cost;
            with_summary = true;
        }
    }

    // the opening must not overlap the paragraphs already kept as "recent"
    let recent_start = paragraphs.len() - recent.len();
    let mut opening: Vec<&str> = Vec::new();
    let mut opening_used = used + 2 + OPENING_TAG.chars().count();
    for paragraph in paragraphs.iter().take(OPENING_PARAGRAPHS.min(recent_start)) {
        let cost = paragraph.chars().count() + 2;
        if opening_used + cost > limit {
            break;
        }
        opening_used += cost;
        opening.push(paragraph);
    }

    let mut sections = Vec::with_capacity(3);
    if !opening.is_empty() {
        sections.push(format!("{OPENING_TAG}{}", opening.join("\n\n")));
    }
    if with_summary {
        sections.push(format!("{SUMMARY_TAG}{summary}"));
    }
    sections.push(format!("{RECENT_TAG}{}", recent.join("\n\n")));
    sections.join("\n\n")
}

/// How a writing style shapes the model's voice.
pub(crate) fn style_instruction(style: &str) -> &'static str {
    match style {
        "formal" => "Use a formal, literary register with measured, polished sentences.",
        "conversational" => {
            "Keep the narration conversational and immediate, the way the book speaks."
        }
        "poetic" => "Lean into lyrical, poetic imagery without losing the plot.",
        "terse" => "Keep sentences terse and propulsive; cut every unnecessary word.",
        _ => "Match the voice, tone and register already established by the book.",
    }
}

pub(crate) fn build_user_prompt(
    info: &StoryInfo,
    summary: &str,
    paragraphs: &[String],
    num: usize,
    settings: &Settings,
) -> String {
    let mut prompt = String::from("Story bible:\n");
    let mut push_line = |label: &str, value: &str| {
        if !value.trim().is_empty() {
            prompt.push_str(&format!("- {label}: {}\n", value.trim()));
        }
    };
    push_line("Title", &info.title);
    push_line("Genre", &info.genre);
    push_line("Premise", &info.premise);
    push_line("Characters", &info.characters.join(", "));
    push_line("Tone", &info.tone);

    prompt.push_str("\nStory so far:\n");
    prompt.push_str(&story_text(summary, paragraphs, CONTEXT_CHAR_LIMIT));
    prompt.push('\n');

    if let Some(last) = paragraphs.last() {
        let last = last.trim();
        let total = last.chars().count();
        let skipped = total.saturating_sub(LAST_PARAGRAPH_ECHO_LIMIT);
        let tail: String = last.chars().skip(skipped).collect();
        let echoed = if skipped > 0 {
            format!("…{tail}")
        } else {
            tail
        };
        prompt.push_str(&format!(
            "\nLast paragraph (continue from here):\n{echoed}\n"
        ));
    }

    prompt.push_str(&format!(
        "\nWrite the next paragraph ({min}-{max} words) continuing directly after the \
         last paragraph. {style}\n\
         Write in the same language and script as the story text.\n\
         Return exactly {num} diverse continuations as JSON only, \
         in this shape:\n{{\"suggestions\": [\"...\", \"...\"]}}\n\
         Each continuation must keep character names and established facts, match \
         the genre and tone, avoid wording already used in the story, and differ \
         from the others in event or angle.",
        min = settings.min_words,
        max = settings.max_words,
        style = style_instruction(&settings.style),
    ));
    prompt
}

/// Pulls `{"suggestions": [...]}` out of an AI reply (possibly wrapped in prose
/// or code fences), falling back to blank-line-separated paragraphs.
pub(crate) fn extract_suggestions(raw: &str) -> Option<Vec<String>> {
    // prose before the JSON may contain brace examples of its own; the reply
    // is the first object that actually carries a suggestions array
    for object in json_objects(raw) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&object)
            && let Some(items) = value.get("suggestions").and_then(|v| v.as_array())
        {
            let collected: Vec<String> = items
                .iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if !collected.is_empty() {
                return Some(collected);
            }
        }
    }

    let blocks: Vec<String> = raw
        .split("\n\n")
        .map(str::trim)
        .filter(|b| !b.is_empty() && !b.starts_with('{') && !b.starts_with("```"))
        .map(str::to_string)
        .collect();
    if blocks.is_empty() {
        None
    } else {
        Some(blocks)
    }
}

/// Reads suggestion strings out of a JSON reply that is still arriving:
/// complete strings become cards immediately, the last one stays "partial"
/// so the writer can show it being typed.
#[derive(Default)]
pub(crate) struct SuggestionStream {
    raw: String,
}

impl SuggestionStream {
    pub(crate) fn push(&mut self, chunk: &str) {
        self.raw.push_str(chunk);
    }

    /// `(completed, in_progress)`; both empty while the array has not started.
    pub(crate) fn snapshot(&self) -> (Vec<String>, Option<String>) {
        let Some(key) = self.raw.find("\"suggestions\"") else {
            return (Vec::new(), None);
        };
        let rest = &self.raw[key + "\"suggestions\"".len()..];
        let Some(bracket) = rest.find('[') else {
            return (Vec::new(), None);
        };
        parse_string_array(&rest[bracket + 1..])
    }
}

/// Walks a JSON array body of strings without requiring it to be complete.
fn parse_string_array(body: &str) -> (Vec<String>, Option<String>) {
    let chars: Vec<char> = body.chars().collect();
    let mut items = Vec::new();
    let mut i = 0;
    loop {
        while i < chars.len() && (chars[i].is_whitespace() || chars[i] == ',') {
            i += 1;
        }
        if i >= chars.len() || chars[i] == ']' {
            break;
        }
        if chars[i] != '"' {
            // Tolerate stray tokens between strings rather than stalling.
            i += 1;
            continue;
        }
        i += 1;
        let mut text = String::new();
        let mut closed = false;
        while i < chars.len() {
            match chars[i] {
                '\\' if i + 1 < chars.len() => {
                    match chars[i + 1] {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        'r' => text.push('\r'),
                        'b' => text.push('\u{0008}'),
                        'f' => text.push('\u{000C}'),
                        '"' => text.push('"'),
                        '\\' => text.push('\\'),
                        '/' => text.push('/'),
                        'u' => {
                            if i + 5 < chars.len() {
                                let hex: String = chars[i + 2..i + 6].iter().collect();
                                if let Ok(code) = u32::from_str_radix(&hex, 16) {
                                    // a high surrogate is only half a character:
                                    // pair it with the low surrogate that follows
                                    if (0xD800..0xDC00).contains(&code)
                                        && i + 11 < chars.len()
                                        && chars[i + 6] == '\\'
                                        && chars[i + 7] == 'u'
                                    {
                                        let low_hex: String = chars[i + 8..i + 12].iter().collect();
                                        if let Ok(low) = u32::from_str_radix(&low_hex, 16)
                                            && (0xDC00..0xE000).contains(&low)
                                        {
                                            let scalar =
                                                0x1_0000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                            if let Some(ch) = char::from_u32(scalar) {
                                                text.push(ch);
                                            }
                                            i += 6;
                                        }
                                    } else if let Some(ch) = char::from_u32(code) {
                                        text.push(ch);
                                    }
                                }
                                i += 4;
                            }
                        }
                        other => text.push(other),
                    }
                    i += 2;
                }
                '"' => {
                    i += 1;
                    closed = true;
                    break;
                }
                c => {
                    text.push(c);
                    i += 1;
                }
            }
        }
        if closed {
            if !text.trim().is_empty() {
                items.push(text.trim().to_string());
            }
        } else {
            // a just-opened string is not a visible "writing" card yet
            return (items, (!text.is_empty()).then_some(text));
        }
    }
    (items, None)
}

/// Returns every balanced JSON object in the text, string-aware so braces
/// inside string values do not cut one short.
fn json_objects(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut objects = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    let mut in_string = false;
    let mut escape = false;

    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0
                    && let Some(object_start) = start.take()
                {
                    objects.push(chars[object_start..=i].iter().collect());
                }
            }
            _ => {}
        }
    }
    objects
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> StoryInfo {
        StoryInfo {
            title: "The Locked Room".to_string(),
            author: String::new(),
            genre: "Mystery".to_string(),
            premise: "A detective investigates a sealed room.".to_string(),
            characters: vec!["Mara".to_string(), "Ives".to_string()],
            tone: "Dark".to_string(),
        }
    }

    fn paragraphs(count: usize) -> Vec<String> {
        (0..count)
            .map(|i| format!("Paragraph number {i} text."))
            .collect()
    }

    #[test]
    fn prompt_contains_the_bible_and_the_contract() {
        let prompt = build_user_prompt(&info(), "", &paragraphs(2), 3, &Settings::default());
        assert!(prompt.contains("Title: The Locked Room"));
        assert!(prompt.contains("Genre: Mystery"));
        assert!(prompt.contains("Premise: A detective"));
        assert!(prompt.contains("Characters: Mara, Ives"));
        assert!(prompt.contains("Tone: Dark"));
        assert!(prompt.contains("exactly 3 diverse continuations"));
        assert!(prompt.contains(r#"{"suggestions": ["...", "..."]}"#));
        assert!(
            !build_user_prompt(&StoryInfo::default(), "", &[], 2, &Settings::default())
                .contains("- Title:")
        );
    }

    #[test]
    fn system_prompt_is_a_persona_not_instructions_to_the_user() {
        let system = build_system_prompt();
        assert!(system.contains("novelist"));
        assert!(!system.contains("suggestions"));
    }

    #[test]
    fn prompt_echoes_the_last_paragraph_to_anchor_the_continuation() {
        let paras = paragraphs(3);
        let prompt = build_user_prompt(&info(), "", &paras, 3, &Settings::default());
        assert!(prompt.contains("Last paragraph (continue from here):"));
        assert!(prompt.contains("Paragraph number 2 text."));
        assert!(
            build_user_prompt(&info(), "", &[], 3, &Settings::default()).contains("Story so far")
        );
    }

    #[test]
    fn prompt_carries_writing_options() {
        let settings = Settings {
            min_words: 60,
            max_words: 140,
            style: "terse".to_string(),
            ..Settings::default()
        };
        let prompt = build_user_prompt(&info(), "", &paragraphs(2), 3, &settings);
        assert!(prompt.contains("60-140 words"));
        assert!(prompt.contains("terse and propulsive"));
        assert!(prompt.contains("same language and script"));
        assert_eq!(style_instruction("nope"), style_instruction("match"));
        assert_ne!(style_instruction("formal"), style_instruction("poetic"));
    }

    #[test]
    fn prompt_demands_diversity_and_anti_repetition() {
        let prompt = build_user_prompt(&info(), "", &paragraphs(2), 3, &Settings::default());
        assert!(prompt.contains("diverse continuations"));
        assert!(prompt.contains("avoid wording already used in the story"));
        assert!(prompt.contains("differ from the others in event or angle"));
    }

    #[test]
    fn prompt_stays_bounded_even_with_a_pasted_chapter() {
        let paragraphs = vec![
            "Opening line.".to_string(),
            format!("{} END-MARKER", "y".repeat(20_000)),
        ];
        let prompt = build_user_prompt(&info(), "", &paragraphs, 3, &Settings::default());
        // the anchor still points at the end of the story…
        assert!(prompt.contains("END-MARKER"));
        // …but neither the story text nor the echo repeats the whole chapter
        assert!(!prompt.contains(&paragraphs[1]));
        assert!(prompt.chars().count() < CONTEXT_CHAR_LIMIT + LAST_PARAGRAPH_ECHO_LIMIT + 2_000);
    }

    #[test]
    fn prompt_carries_the_summary_once_the_story_is_truncated() {
        let long: Vec<String> = (0..10)
            .map(|i| format!("Paragraph {i} {}", "x".repeat(3_000)))
            .collect();
        let prompt = build_user_prompt(
            &info(),
            "Mara found the key.",
            &long,
            3,
            &Settings::default(),
        );
        assert!(prompt.contains("[Story summary so far]\nMara found the key."));
        assert!(prompt.contains("[Opening]"));
        assert!(!prompt.contains(&long[4]));
    }

    #[test]
    fn story_text_keeps_everything_while_it_fits() {
        let text = story_text("", &paragraphs(5), 16_000);
        assert_eq!(text, paragraphs(5).join("\n\n"));
    }

    #[test]
    fn story_text_truncates_around_the_limit() {
        let paras = paragraphs(10);
        let full = paras.join("\n\n");
        // Just under the limit: untouched.
        assert_eq!(story_text("", &paras, full.chars().count()), full);
        // One char over: opening + closing are kept, the middle is dropped.
        let cut = story_text("", &paras, full.chars().count() - 1);
        assert!(cut.contains("[Opening]"));
        assert!(cut.contains("Paragraph number 0"));
        assert!(cut.contains("Paragraph number 1"));
        assert!(!cut.contains("Paragraph number 5"));
        assert!(cut.contains("[Most recent]"));
        assert!(cut.contains("Paragraph number 9"));
        assert!(!cut.contains("[Story summary so far]"));
    }

    #[test]
    fn story_text_includes_the_summary_section_when_present() {
        // a budget that leaves room for the summary *and* the recent text
        let cut = story_text("Mara found the key.", &paragraphs(10), 200);
        assert!(cut.contains("[Story summary so far]\nMara found the key."));
        assert_eq!(
            story_text("   ", &paragraphs(10), 200)
                .matches("[Story summary")
                .count(),
            0
        );
    }

    #[test]
    fn story_text_never_exceeds_the_limit() {
        let short = paragraphs(10);
        for limit in [30, 50, 100, 200, 257, 258, 400] {
            for summary in ["", "Mara found the key."] {
                let text = story_text(summary, &short, limit);
                assert!(
                    text.chars().count() <= limit,
                    "limit {limit} got {} chars",
                    text.chars().count()
                );
            }
        }
        // a chapter pasted as one paragraph still fits the budget, tail kept
        let huge = vec!["z".repeat(40_000)];
        let text = story_text("", &huge, 16_000);
        assert_eq!(text.chars().count(), 16_000);
        assert!(text.starts_with('z') && text.ends_with('z'));
        assert_eq!(story_text("", &huge, 0), "");
    }

    #[test]
    fn story_text_keeps_the_newest_paragraph_when_everything_is_over_budget() {
        let paras: Vec<String> = (0..6)
            .map(|i| format!("Para{} {}", i, "x".repeat(5_000)))
            .collect();
        let text = story_text("Summary.", &paras, 16_000);
        assert!(text.chars().count() <= 16_000);
        assert!(text.contains("Para5"));
        assert!(!text.contains("Para0"));
        assert!(text.contains("[Story summary so far]"));
    }

    #[test]
    fn story_text_keeps_few_huge_paragraphs_within_the_budget() {
        let paras = vec!["x".repeat(500), "y".repeat(500), "z".repeat(500)];
        let text = story_text("", &paras, 1_000);
        assert!(text.chars().count() <= 1_000);
        // the opening cannot be added, the newest paragraph still can
        assert!(text.contains("zzzz"));
        assert!(!text.contains("xxxx"));
    }

    #[test]
    fn suggestion_stream_reveals_strings_as_they_complete() {
        let mut stream = SuggestionStream::default();
        assert_eq!(stream.snapshot(), (Vec::new(), None));
        stream.push("{\"suggestions\": [\"The door");
        let (items, partial) = stream.snapshot();
        assert!(items.is_empty());
        assert_eq!(partial.as_deref(), Some("The door"));

        stream.push(" opened.\", \"The");
        let (items, partial) = stream.snapshot();
        assert_eq!(items, vec!["The door opened.".to_string()]);
        assert_eq!(partial.as_deref(), Some("The"));

        stream.push(" lantern flickered.\", \"A third");
        let (items, partial) = stream.snapshot();
        assert_eq!(
            items,
            vec![
                "The door opened.".to_string(),
                "The lantern flickered.".to_string()
            ]
        );
        assert_eq!(partial.as_deref(), Some("A third"));
    }

    #[test]
    fn suggestion_stream_decodes_escapes_and_stops_at_the_array_end() {
        let mut stream = SuggestionStream::default();
        stream.push(r#"{"suggestions": ["line\none \"quoted\"", "two"]} trailing"#);
        let (items, partial) = stream.snapshot();
        assert_eq!(
            items,
            vec!["line\none \"quoted\"".to_string(), "two".to_string()]
        );
        assert_eq!(partial, None);
    }

    #[test]
    fn suggestion_stream_decodes_surrogate_pairs_and_control_escapes() {
        let mut stream = SuggestionStream::default();
        stream.push("{\"suggestions\": [\"a\\rb\\fc\\bd \\ud83d\\ude00 face\", \"next");
        let (items, partial) = stream.snapshot();
        assert_eq!(items, vec!["a\rb\u{000C}c\u{0008}d 😀 face".to_string()]);
        assert_eq!(partial.as_deref(), Some("next"));
    }

    #[test]
    fn suggestion_stream_keeps_an_just_opened_string_hidden() {
        let mut stream = SuggestionStream::default();
        stream.push(r#"{"suggestions": ["done", ""#);
        let (items, partial) = stream.snapshot();
        assert_eq!(items, vec!["done".to_string()]);
        assert_eq!(partial, None);
    }

    #[test]
    fn extract_skips_brace_examples_before_the_reply_object() {
        let raw = "For example {\"shape\": {}} — here is yours: \
                   {\"suggestions\": [\"Real one.\"]}";
        assert_eq!(
            extract_suggestions(raw),
            Some(vec!["Real one.".to_string()])
        );
    }

    #[test]
    fn suggestion_stream_tolerates_prose_before_the_json() {
        let mut stream = SuggestionStream::default();
        stream.push("Sure, here you go: {\"suggestions\": [\"Alpha.");
        let (items, partial) = stream.snapshot();
        assert!(items.is_empty());
        assert_eq!(partial.as_deref(), Some("Alpha."));
    }

    #[test]
    fn extract_reads_pure_json() {
        let raw = r#"{"suggestions": ["First option.", "Second option."]}"#;
        assert_eq!(
            extract_suggestions(raw),
            Some(vec![
                "First option.".to_string(),
                "Second option.".to_string()
            ])
        );
    }

    #[test]
    fn extract_reads_json_wrapped_in_prose_and_fences() {
        let raw =
            "Sure! Here you go:\n```json\n{\"suggestions\": [\"Alpha.\", \"Beta.\"]}\n```\nEnjoy!";
        assert_eq!(
            extract_suggestions(raw),
            Some(vec!["Alpha.".to_string(), "Beta.".to_string()])
        );
    }

    #[test]
    fn extract_handles_braces_inside_string_values() {
        let raw = r#"{"suggestions": ["He said {hello} and closed the door."]}"#;
        assert_eq!(
            extract_suggestions(raw),
            Some(vec!["He said {hello} and closed the door.".to_string()])
        );
    }

    #[test]
    fn extract_falls_back_to_blank_line_blocks() {
        let raw = "First possible paragraph.\n\nSecond possible paragraph.";
        assert_eq!(
            extract_suggestions(raw),
            Some(vec![
                "First possible paragraph.".to_string(),
                "Second possible paragraph.".to_string()
            ])
        );
    }

    #[test]
    fn extract_rejects_garbage_and_empty_json() {
        assert_eq!(extract_suggestions(""), None);
        assert_eq!(extract_suggestions("   \n\n   "), None);
        assert_eq!(extract_suggestions(r#"{"suggestions": []}"#), None);
        assert_eq!(extract_suggestions("```json\n```"), None);
    }
}
