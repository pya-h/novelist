use crate::domain::StoryInfo;

/// Char budget for the story text inside a prompt. 16 000 chars ≈ 4 k tokens,
/// safely below every preset's context window.
pub const CONTEXT_CHAR_LIMIT: usize = 16_000;
const OPENING_PARAGRAPHS: usize = 2;
const CLOSING_PARAGRAPHS: usize = 3;

pub fn build_system_prompt() -> &'static str {
    "You are an experienced novelist's editor. You continue a story the author is \
     writing, one paragraph at a time. You respect everything already established: \
     character names and traits, facts, plot, genre and tone. You never repeat \
     wording from the existing text and you never summarize or comment on the story."
}

/// Compresses the story text to fit `limit`: the full text while it fits, and
/// otherwise the opening paragraphs, the rolling summary and the most recent
/// paragraphs — the parts a continuation must stay consistent with.
pub fn story_text(summary: &str, paragraphs: &[String], limit: usize) -> String {
    let full = paragraphs.join("\n\n");
    if full.chars().count() <= limit {
        return full;
    }
    if paragraphs.len() <= OPENING_PARAGRAPHS + CLOSING_PARAGRAPHS {
        // Few but huge paragraphs: keeping them beats losing continuity.
        return full;
    }

    let mut parts = Vec::new();
    let opening: Vec<&str> = paragraphs
        .iter()
        .take(OPENING_PARAGRAPHS)
        .map(String::as_str)
        .collect();
    parts.push(format!("[Opening]\n{}", opening.join("\n\n")));

    if !summary.trim().is_empty() {
        parts.push(format!("[Story summary so far]\n{}", summary.trim()));
    }

    let closing_start = paragraphs.len() - CLOSING_PARAGRAPHS;
    let closing: Vec<&str> = paragraphs[closing_start..]
        .iter()
        .map(String::as_str)
        .collect();
    parts.push(format!("[Most recent]\n{}", closing.join("\n\n")));

    parts.join("\n\n")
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
        prompt.push_str(&format!(
            "\nLast paragraph (continue from here):\n{}\n",
            last.trim()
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
        let cut = story_text("Mara found the key.", &paragraphs(10), 100);
        assert!(cut.contains("[Story summary so far]\nMara found the key."));
        assert_eq!(
            story_text("   ", &paragraphs(10), 100)
                .matches("[Story summary")
                .count(),
            0
        );
    }

    #[test]
    fn story_text_keeps_few_huge_paragraphs_whole() {
        let paras = vec!["x".repeat(500), "y".repeat(500), "z".repeat(500)];
        assert_eq!(story_text("", &paras, 10), paras.join("\n\n"));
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
