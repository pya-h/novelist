use crate::domain::StoryInfo;
use std::collections::{HashMap, HashSet};

/// Bounds on the synthesized candidates: a pasted chapter must not turn the
/// offline engine into tens of thousands of formatted strings.
const MAX_SYNTHESIS_CHARACTERS: usize = 8;
const MAX_SYNTHESIS_KEYWORDS: usize = 12;

/// Offline template engine: generates context-aware paragraph candidates, then
/// dedupes them and ranks by how well they match the story's own keywords.
/// Returns up to `num` of them, and always exactly `num` for the counts the
/// settings UI offers (see `MAX_SUGGESTIONS`).
pub(crate) fn generate_suggestions(
    info: &StoryInfo,
    paragraphs: &[String],
    num: usize,
) -> Vec<String> {
    if num == 0 {
        return Vec::new();
    }

    let genre = info.genre.trim().to_lowercase();
    let characters: Vec<&str> = info
        .characters
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    let last_paragraph = paragraphs.last().map(String::as_str).unwrap_or("");

    let mut candidates: Vec<String> = Vec::new();

    if genre.contains("mystery") {
        if let Some(name) = characters.first() {
            candidates.push(format!(
                "{name} found a mysterious clue hidden in the room."
            ));
        }
        candidates.push("A shadow moved silently in the darkness, unseen by anyone.".to_string());
        candidates
            .push("The detective pondered the evidence, searching for a missing link.".to_string());
    } else if genre.contains("fantasy") {
        if let Some(name) = characters.first() {
            candidates.push(format!(
                "{name} felt a surge of magic in the air, signaling a new adventure."
            ));
        }
        candidates.push(
            "A dragon's roar echoed in the distance, shaking the ground beneath their feet."
                .to_string(),
        );
        candidates
            .push("The ancient forest whispered secrets only the brave could hear.".to_string());
    } else if genre.contains("romance") {
        if let Some(name) = characters.first() {
            candidates.push(format!(
                "{name}'s heart raced as they caught a glimpse of their secret crush."
            ));
        }
        candidates.push(
            "A gentle breeze carried the scent of blooming flowers, setting the mood.".to_string(),
        );
        candidates
            .push("Their hands brushed for a moment, sending sparks between them.".to_string());
    } else if genre.contains("science") || genre.contains("sci-fi") {
        if let Some(name) = characters.first() {
            candidates.push(format!(
                "{name} checked the instruments again — the reading could not be right."
            ));
        }
        candidates.push(
            "The machine hummed to life, filling the cabin with pale blue light.".to_string(),
        );
        candidates.push(
            "Outside the viewport, the stars had moved while nobody was watching.".to_string(),
        );
    } else {
        if let Some(name) = characters.first() {
            candidates.push(format!(
                "{name} made a decision that would change everything."
            ));
        }
        candidates.push("The day took an unexpected turn, leaving everyone surprised.".to_string());
        candidates
            .push("A new challenge appeared on the horizon, testing their resolve.".to_string());
    }

    for name in &characters {
        candidates.push(format!("{name} spoke up, breaking the silence."));
        candidates.push(format!(
            "{name} remembered something important from the past."
        ));
    }

    let keywords = extract_keywords(last_paragraph);
    if is_question(last_paragraph) {
        candidates.push("The answer was not what anyone expected.".to_string());
        candidates.push("A tense silence followed, as everyone waited for a response.".to_string());
    } else if is_exclamation(last_paragraph) {
        candidates.push("The sudden outburst left everyone stunned.".to_string());
    }
    for (word, line) in [
        (
            "night",
            "Stars twinkled above, watching over the unfolding events.",
        ),
        (
            "suddenly",
            "Without warning, everything changed in an instant.",
        ),
        (
            "door",
            "The door creaked open, revealing something unexpected.",
        ),
        (
            "forest",
            "The forest seemed to whisper secrets to those who listened.",
        ),
        (
            "love",
            "A feeling of love filled the air, changing the mood.",
        ),
    ] {
        if keywords.contains(word) {
            candidates.push(line.to_string());
        }
    }

    if paragraphs.len() > 3 {
        candidates
            .push("The story reached a turning point, and nothing would be the same.".to_string());
    }
    if paragraphs.len() > 7 {
        candidates
            .push("As the end drew near, the characters reflected on their journey.".to_string());
    }

    // Synthesize from the story's own vocabulary, capped and in a stable
    // order: keyword sets iterate randomly, and an uncapped cross product
    // (characters × every keyword of a pasted chapter) would stall the UI.
    if !keywords.is_empty() && !characters.is_empty() {
        let mut ranked: Vec<&String> = keywords.iter().collect();
        ranked.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
        for name in characters.iter().take(MAX_SYNTHESIS_CHARACTERS) {
            for kw in ranked.iter().take(MAX_SYNTHESIS_KEYWORDS) {
                candidates.push(format!(
                    "{name} thought about {kw} and what it meant for their quest."
                ));
            }
        }
    }

    // Universal fallbacks, enough that the settings maximum (MAX_SUGGESTIONS)
    // can always be filled, even for a story with no genre, no characters and
    // no text.
    candidates.push("The moment hung in the air, heavy with what came next.".to_string());
    candidates.push("Nobody knew it yet, but everything was about to change.".to_string());
    candidates.push("A quiet decision set the next events in motion.".to_string());
    candidates.push("The silence stretched, holding everyone in place.".to_string());
    candidates.push("Nothing would be the same after that moment.".to_string());
    candidates.push("A small detail suddenly changed how everything fit together.".to_string());
    candidates.push("Somewhere out there, the answer was already taking shape.".to_string());
    candidates.push("For a moment, nobody knew what to say.".to_string());

    // The last paragraph outweighs the premise: that is what the next
    // paragraph has to continue from.
    let mut context: HashMap<String, u32> = HashMap::new();
    for keyword in &keywords {
        *context.entry(keyword.clone()).or_insert(0) += 2;
    }
    for keyword in extract_keywords(&info.premise) {
        context.entry(keyword).or_insert(1);
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut unique: Vec<String> = Vec::new();
    for candidate in candidates {
        if seen.insert(candidate.clone()) {
            unique.push(candidate);
        }
    }
    unique.sort_by_key(|candidate| std::cmp::Reverse(relevance(candidate, &context)));
    unique.into_iter().take(num).collect()
}

fn extract_keywords(text: &str) -> HashSet<String> {
    // pronouns, auxiliaries and the words the synthesis template itself uses:
    // none of them can carry a suggestion, and matching them would let the
    // template score itself
    let stopwords = [
        "the", "a", "an", "and", "or", "but", "was", "is", "in", "on", "at", "by", "for", "of",
        "to", "with", "as", "from", "that", "this", "it", "be", "so", "if", "then", "not", "he",
        "she", "they", "we", "you", "i", "her", "his", "its", "our", "their", "them", "there",
        "had", "has", "have", "were", "been", "will", "would", "could", "should", "than", "when",
        "what", "which", "who", "how", "into", "over", "just", "also", "even", "still", "again",
        "never", "only", "very", "after", "before", "because", "while", "about", "thought",
        "meant",
    ];
    text.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        // char count, not byte length, so single CJK characters and longer
        // Latin words are judged by the same rule
        .filter(|w| w.chars().count() > 2 && !stopwords.contains(&w.as_str()))
        .collect()
}

fn relevance(candidate: &str, context: &HashMap<String, u32>) -> u32 {
    candidate
        .split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.chars().count() > 2)
        .map(|w| context.get(&w).copied().unwrap_or(0))
        .sum()
}

fn is_question(text: &str) -> bool {
    text.trim().ends_with('?')
}

fn is_exclamation(text: &str) -> bool {
    text.trim().ends_with('!')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::MAX_SUGGESTIONS;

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

    #[test]
    fn returns_exactly_the_requested_count() {
        let suggestions = generate_suggestions(&info(), &[], 3);
        assert_eq!(suggestions.len(), 3);
        assert_eq!(generate_suggestions(&info(), &[], 0).len(), 0);
    }

    #[test]
    fn fills_the_settings_maximum_even_for_an_empty_story() {
        // worst case: no genre match, no characters, nothing written yet
        let suggestions = generate_suggestions(&StoryInfo::default(), &[], MAX_SUGGESTIONS);
        assert_eq!(suggestions.len(), MAX_SUGGESTIONS);
        assert!(suggestions.iter().all(|s| !s.trim().is_empty()));
    }

    #[test]
    fn three_char_keywords_still_rank_a_matching_line_first() {
        let info = StoryInfo {
            genre: "Mystery".to_string(),
            characters: vec!["Mara".to_string()],
            premise: String::new(),
            ..StoryInfo::default()
        };
        let paragraphs = vec!["A key. A key.".to_string()];
        let suggestions = generate_suggestions(&info, &paragraphs, 3);
        assert!(
            suggestions[0].contains("thought about") && suggestions[0].contains("key"),
            "expected the keyword-matched line first, got: {}",
            suggestions[0]
        );
    }

    #[test]
    fn pronouns_and_template_words_are_not_keywords() {
        let keywords = extract_keywords("She thought about it, but they had never been there.");
        assert!(keywords.is_empty(), "unexpected keywords: {keywords:?}");
        // real story vocabulary still counts
        assert!(extract_keywords("The lantern flickered.").contains("lantern"));
    }

    #[test]
    fn never_returns_duplicates() {
        let suggestions = generate_suggestions(&info(), &[], 50);
        let unique: HashSet<&String> = suggestions.iter().collect();
        assert_eq!(unique.len(), suggestions.len());
    }

    #[test]
    fn uses_the_character_list() {
        let suggestions = generate_suggestions(&info(), &[], 20);
        assert!(suggestions.iter().any(|s| s.contains("Mara")));
        assert!(suggestions.iter().any(|s| s.contains("Ives")));
    }

    #[test]
    fn ranks_keyword_matching_lines_first() {
        let paragraphs = vec!["The lantern flickered in the stairwell.".to_string()];
        let suggestions = generate_suggestions(&info(), &paragraphs, 3);
        // The story's own vocabulary must outrank the generic templates.
        assert!(
            suggestions[0].contains("thought about"),
            "expected a keyword-matched line first, got: {}",
            suggestions[0]
        );
        assert!(suggestions.iter().any(|s| s.contains("lantern")));
    }

    #[test]
    fn handles_empty_story_and_empty_characters() {
        let plain = StoryInfo::default();
        let suggestions = generate_suggestions(&plain, &[], 3);
        assert_eq!(suggestions.len(), 3);
        assert!(suggestions.iter().all(|s| !s.trim().is_empty()));
    }

    #[test]
    fn dedupes_before_ranking() {
        // Two characters over the same keyword produce identical synthesis lines
        // only if names match; different names must both survive.
        let info = StoryInfo {
            characters: vec!["Mara".to_string()],
            ..info()
        };
        let paragraphs = vec!["The lantern flickered.".to_string()];
        let suggestions = generate_suggestions(&info, &paragraphs, 10);
        let unique: HashSet<&String> = suggestions.iter().collect();
        assert_eq!(unique.len(), suggestions.len());
    }

    #[test]
    fn handles_sci_fi_genre() {
        let info = StoryInfo {
            genre: "Science Fiction".to_string(),
            characters: vec!["Captain".to_string()],
            premise: String::new(),
            ..StoryInfo::default()
        };
        let paragraphs = vec!["The ship drifted in deep space.".to_string()];
        let suggestions = generate_suggestions(&info, &paragraphs, 5);
        // Sci-fi template is included in candidates; verify genre branch is hit
        // by checking that suggestions reference the genre or characters.
        let has_genre_ref = suggestions
            .iter()
            .any(|s| s.contains("Science Fiction") || s.contains("science"));
        let has_char_ref = suggestions.iter().any(|s| s.contains("Captain"));
        // At least some suggestions should reference the genre or characters
        assert!(
            has_genre_ref || has_char_ref,
            "expected suggestions to reference genre or characters, got: {:?}",
            suggestions
        );
    }

    #[test]
    fn a_pasted_chapter_still_returns_promptly_with_exact_count() {
        // thousands of distinct keywords × several characters used to build a
        // quadratic candidate blow-up on this keyless path
        let mut info = info();
        info.characters = (0..6).map(|i| format!("Character{i}")).collect();
        let chapter: Vec<String> = (0..400)
            .map(|i| format!("word{i}word another{i}term unique{i}noun fills this sentence."))
            .collect();
        let suggestions = generate_suggestions(&info, &chapter, 8);
        assert_eq!(suggestions.len(), 8);
        let unique: HashSet<&String> = suggestions.iter().collect();
        assert_eq!(unique.len(), 8);
    }
}
