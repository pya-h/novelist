use crate::domain::StoryInfo;
use crate::prompt::{CONTEXT_CHAR_LIMIT, story_text};

/// After the first (lazy) summary, refresh it on every 4th accepted paragraph.
pub(crate) const SUMMARY_REFRESH_EVERY: usize = 4;
/// Hard cap so a rambling model reply cannot bloat future prompts.
pub(crate) const SUMMARY_CHAR_LIMIT: usize = 1_200;
/// What the model is asked to stay within; the char cap above is the backstop.
pub(crate) const SUMMARY_MAX_WORDS: usize = 120;

/// The rolling summary is generated lazily — only once the story outgrows the
/// prompt budget — and then refreshed every `SUMMARY_REFRESH_EVERY` accepted
/// paragraphs. A failed attempt records `summary_at` too, so a provider that
/// is down does not get a doomed request on every new paragraph.
pub(crate) fn summary_due(
    summary: &str,
    summary_at: usize,
    paragraphs: &[String],
    limit: usize,
) -> bool {
    // saturating: a hand-corrupted stored count must not overflow the pacing math
    let retry_at = summary_at.saturating_add(SUMMARY_REFRESH_EVERY);
    if summary.trim().is_empty() {
        // sum per-paragraph counts (plus the blank-line joins) instead of
        // building the whole joined string just to measure it
        let joined_len = paragraphs.iter().map(|p| p.chars().count()).sum::<usize>()
            + 2 * paragraphs.len().saturating_sub(1);
        let crossed = joined_len > limit;
        crossed && (summary_at == 0 || paragraphs.len() >= retry_at)
    } else {
        paragraphs.len() >= retry_at
    }
}

pub(crate) fn clamp_summary(text: &str) -> String {
    let trimmed = text.trim();
    let mut out: String = trimmed.chars().take(SUMMARY_CHAR_LIMIT).collect();
    if out.chars().count() < trimmed.chars().count() {
        out.push('…');
    }
    out
}

/// Builds the summarization request. The input itself goes through the same
/// truncation as a suggestion prompt, so summarizing a very long story never
/// exceeds the context budget either.
pub(crate) fn build_summary_request(
    info: &StoryInfo,
    paragraphs: &[String],
    current: &str,
) -> (String, String) {
    let system = "You are a story editor maintaining a continuity summary for a \
                  novel in progress. Reply with the summary text only — no \
                  preamble, no headings, no formatting.";

    let mut user = String::from("Story bible:\n");
    let characters = info.characters.join(", ");
    for (label, value) in [
        ("Title", info.title.as_str()),
        ("Genre", info.genre.as_str()),
        ("Premise", info.premise.as_str()),
        ("Characters", characters.as_str()),
        ("Tone", info.tone.as_str()),
    ] {
        if !value.trim().is_empty() {
            user.push_str(&format!("- {label}: {}\n", value.trim()));
        }
    }

    // the previous summary is appended separately below, so keep it out of
    // story_text (which would embed it again) and reserve room for it
    let reserve = if current.trim().is_empty() {
        0
    } else {
        current.chars().count() + 64
    };
    let budget = CONTEXT_CHAR_LIMIT.saturating_sub(reserve);
    user.push_str("\nStory so far (possibly condensed):\n");
    user.push_str(&story_text("", paragraphs, budget));

    if !current.trim().is_empty() {
        user.push_str("\n\nPrevious summary (update it, do not restart from scratch):\n");
        user.push_str(current.trim());
    }

    user.push_str(&format!(
        "\n\nWrite an updated continuity summary in at most {SUMMARY_MAX_WORDS} words: keep \
         character names, established facts, current plot state and unresolved \
         threads."
    ));
    (system.to_string(), user)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraphs(count: usize) -> Vec<String> {
        (0..count)
            .map(|i| format!("Paragraph number {i}."))
            .collect()
    }

    #[test]
    fn first_summary_is_lazy_until_the_text_outgrows_the_budget() {
        let small = paragraphs(3);
        assert!(!summary_due("", 0, &small, 16_000));
        // Crossing the limit triggers the first summary.
        assert!(summary_due("", 0, &small, 10));
        // …and nothing happens until it actually crosses.
        let tiny = vec!["x".repeat(50)];
        assert!(!summary_due("", 0, &tiny, 100));
    }

    #[test]
    fn refresh_happens_every_fourth_accepted_paragraph() {
        let paras = paragraphs(10);
        assert!(!summary_due("Old summary.", 10, &paras, 16_000));
        let paras = paragraphs(13);
        assert!(!summary_due("Old summary.", 10, &paras, 16_000));
        let paras = paragraphs(14);
        assert!(summary_due("Old summary.", 10, &paras, 16_000));
    }

    #[test]
    fn a_failed_first_summary_waits_before_retrying() {
        let limit = 100;
        // never attempted: due as soon as the budget is crossed
        assert!(summary_due("", 0, &paragraphs(10), limit));
        // attempted at 10 paragraphs and failed: nothing until 14
        assert!(!summary_due("", 10, &paragraphs(10), limit));
        assert!(!summary_due("", 10, &paragraphs(13), limit));
        assert!(summary_due("", 10, &paragraphs(14), limit));
        // the budget must still be crossed for the first summary
        assert!(!summary_due("", 10, &paragraphs(2), limit));
    }

    #[test]
    fn clamp_keeps_short_text_and_caps_long_text() {
        assert_eq!(
            clamp_summary("  Mara found the key.  "),
            "Mara found the key."
        );
        let long = "word ".repeat(1_000);
        let clamped = clamp_summary(&long);
        assert!(clamped.chars().count() <= SUMMARY_CHAR_LIMIT + 1);
        assert!(clamped.ends_with('…'));
    }

    #[test]
    fn summary_request_carries_bible_story_and_previous_summary() {
        let info = StoryInfo {
            title: "The Locked Room".to_string(),
            genre: "Mystery".to_string(),
            ..StoryInfo::default()
        };
        let (system, user) = build_summary_request(&info, &paragraphs(5), "Mara had the key.");
        assert!(system.contains("continuity summary"));
        assert!(user.contains("Title: The Locked Room"));
        assert!(user.contains("Paragraph number 0."));
        assert!(user.contains("Previous summary (update it"));
        assert!(user.contains("Mara had the key."));
        assert!(user.contains("at most 120 words"));
    }

    #[test]
    fn summary_request_includes_the_previous_summary_exactly_once() {
        let long_paragraphs: Vec<String> = (0..40)
            .map(|i| {
                format!(
                    "Long paragraph {i} with plenty of text to force truncation in the story text."
                )
            })
            .collect();
        let (_, user) =
            build_summary_request(&StoryInfo::default(), &long_paragraphs, "Mara had the key.");
        assert_eq!(user.matches("Mara had the key.").count(), 1);
    }

    #[test]
    fn summary_request_omits_empty_previous_summary() {
        let (_, user) = build_summary_request(&StoryInfo::default(), &paragraphs(3), "  ");
        assert!(!user.contains("Previous summary"));
    }

    #[test]
    fn failed_refresh_retries_every_four_without_losing_the_last_summary() {
        let old_summary = "Old summary.";
        assert!(summary_due(old_summary, 4, &paragraphs(8), 16_000));

        // the caller records a failed attempt at paragraph 8 but leaves `summary` untouched
        assert!(!summary_due(old_summary, 8, &paragraphs(9), 16_000));
        assert!(!summary_due(old_summary, 8, &paragraphs(11), 16_000));
        assert!(summary_due(old_summary, 8, &paragraphs(12), 16_000));
    }

    #[test]
    fn summary_due_with_summary_at_zero_refreshes_every_four() {
        // When a summary text exists but no attempt was recorded (summary_at = 0),
        // it should refresh after every 4 paragraphs.
        let paras = paragraphs(3);
        assert!(!summary_due("Old summary.", 0, &paras, 16_000));
        let paras = paragraphs(4);
        assert!(summary_due("Old summary.", 0, &paras, 16_000));
        let paras = paragraphs(5);
        assert!(summary_due("Old summary.", 0, &paras, 16_000));
    }
}
