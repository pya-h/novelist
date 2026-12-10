use crate::domain::StoryInfo;

/// Char budget for the story text inside a prompt. 16 000 chars ≈ 4 k tokens,
/// safely below every preset's context window.
pub const CONTEXT_CHAR_LIMIT: usize = 16_000;
const OPENING_PARAGRAPHS: usize = 2;
const CLOSING_PARAGRAPHS: usize = 3;
const OPENING_TAG: &str = "[Opening]\n";
const SUMMARY_TAG: &str = "[Story summary so far]\n";
const RECENT_TAG: &str = "[Most recent]\n";
/// The "continue from here" echo is bounded so one pasted chapter cannot
/// double the prompt after the story text was already compressed.
pub const LAST_PARAGRAPH_ECHO_LIMIT: usize = 4_000;

pub fn build_system_prompt() -> &'static str {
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
pub fn story_text(summary: &str, paragraphs: &[String], limit: usize) -> String {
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

pub fn build_user_prompt(
    info: &StoryInfo,
    summary: &str,
    paragraphs: &[String],
    num: usize,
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
        "\nWrite the next paragraph (100-200 words) continuing directly after the \
         last paragraph. Return exactly {num} diverse continuations as JSON only, \
         in this shape:\n{{\"suggestions\": [\"...\", \"...\"]}}\n\
         Each continuation must keep character names and established facts, match \
         the genre and tone, avoid wording already used in the story, and differ \
         from the others in event or angle."
    ));
    prompt
}

/// Pulls `{"suggestions": [...]}` out of an AI reply (possibly wrapped in prose
/// or code fences), falling back to blank-line-separated paragraphs.
pub fn extract_suggestions(raw: &str) -> Option<Vec<String>> {
    if let Some(object) = first_json_object(raw)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&object)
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

/// Returns the first balanced JSON object in the text, string-aware so braces
/// inside string values do not cut it short.
fn first_json_object(raw: &str) -> Option<String> {
    let chars: Vec<char> = raw.chars().collect();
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
                if depth == 0 {
                    let end = i;
                    return Some(chars[start?..=end].iter().collect());
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> StoryInfo {
        StoryInfo {
            title: "The Locked Room".to_string(),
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
        let prompt = build_user_prompt(&info(), "", &paragraphs(2), 3);
        assert!(prompt.contains("Title: The Locked Room"));
        assert!(prompt.contains("Genre: Mystery"));
        assert!(prompt.contains("Premise: A detective"));
        assert!(prompt.contains("Characters: Mara, Ives"));
        assert!(prompt.contains("Tone: Dark"));
        assert!(prompt.contains("exactly 3 diverse continuations"));
        assert!(prompt.contains(r#"{"suggestions": ["...", "..."]}"#));
        assert!(!build_user_prompt(&StoryInfo::default(), "", &[], 2).contains("- Title:"));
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
        let prompt = build_user_prompt(&info(), "", &paras, 3);
        assert!(prompt.contains("Last paragraph (continue from here):"));
        assert!(prompt.contains("Paragraph number 2 text."));
        assert!(build_user_prompt(&info(), "", &[], 3).contains("Story so far"));
    }

    #[test]
    fn prompt_demands_diversity_and_anti_repetition() {
        let prompt = build_user_prompt(&info(), "", &paragraphs(2), 3);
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
        let prompt = build_user_prompt(&info(), "", &paragraphs, 3);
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
        let prompt = build_user_prompt(&info(), "Mara found the key.", &long, 3);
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
