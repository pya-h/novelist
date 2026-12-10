use crate::story_form::StoryInfo;
use std::collections::HashSet;

/// Generates smart, context-aware paragraph suggestions for the story.
pub fn generate_suggestions(
    story_info: &StoryInfo,
    paragraphs: &[String],
    num: usize,
) -> Vec<String> {
    let mut suggestions = Vec::new();
    let genre = story_info.genre.trim().to_lowercase();
    let characters: Vec<&str> = story_info
        .characters
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    let last_paragraph = paragraphs.last().map(String::as_str).unwrap_or("");

    // --- Lightweight NLP helpers ---
    fn extract_keywords(text: &str) -> HashSet<String> {
        let stopwords = [
            "the", "a", "an", "and", "or", "but", "was", "is", "in", "on", "at", "by", "for", "of",
            "to", "with", "as", "from", "that", "this", "it", "be", "so", "if", "then", "not",
            "he", "she", "they", "we", "you", "i",
        ];
        text.split(|c: char| !c.is_alphanumeric())
            .map(|w| w.to_lowercase())
            .filter(|w| w.len() > 2 && !stopwords.contains(&w.as_str()))
            .collect()
    }

    fn is_question(text: &str) -> bool {
        text.trim().ends_with('?')
    }

    fn is_exclamation(text: &str) -> bool {
        text.trim().ends_with('!')
    }

    // --- Genre-based templates ---
    if genre.contains("mystery") {
        if let Some(name) = characters.first() {
            suggestions.push(format!(
                "{name} found a mysterious clue hidden in the room."
            ));
        }
        suggestions.push("A shadow moved silently in the darkness, unseen by anyone.".to_string());
        suggestions
            .push("The detective pondered the evidence, searching for a missing link.".to_string());
    } else if genre.contains("fantasy") {
        if let Some(name) = characters.first() {
            suggestions.push(format!(
                "{name} felt a surge of magic in the air, signaling a new adventure."
            ));
        }
        suggestions.push(
            "A dragon's roar echoed in the distance, shaking the ground beneath their feet."
                .to_string(),
        );
        suggestions
            .push("The ancient forest whispered secrets only the brave could hear.".to_string());
    } else if genre.contains("romance") {
        if let Some(name) = characters.first() {
            suggestions.push(format!(
                "{name}'s heart raced as they caught a glimpse of their secret crush."
            ));
        }
        suggestions.push(
            "A gentle breeze carried the scent of blooming flowers, setting the mood.".to_string(),
        );
        suggestions
            .push("Their hands brushed for a moment, sending sparks between them.".to_string());
    } else {
        // General templates
        if let Some(name) = characters.first() {
            suggestions.push(format!(
                "{name} made a decision that would change everything."
            ));
        }
        suggestions
            .push("The day took an unexpected turn, leaving everyone surprised.".to_string());
        suggestions
            .push("A new challenge appeared on the horizon, testing their resolve.".to_string());
    }

    // --- Character-based dynamic suggestions ---
    for name in &characters {
        suggestions.push(format!("{name} spoke up, breaking the silence."));
        suggestions.push(format!(
            "{name} remembered something important from the past."
        ));
    }

    // --- Last paragraph context (NLP) ---
    let keywords = extract_keywords(last_paragraph);
    if is_question(last_paragraph) {
        suggestions.push("The answer was not what anyone expected.".to_string());
        suggestions
            .push("A tense silence followed, as everyone waited for a response.".to_string());
    } else if is_exclamation(last_paragraph) {
        suggestions.push("The sudden outburst left everyone stunned.".to_string());
    }
    if keywords.contains("night") {
        suggestions.push("Stars twinkled above, watching over the unfolding events.".to_string());
    }
    if keywords.contains("suddenly") {
        suggestions.push("Without warning, everything changed in an instant.".to_string());
    }
    if keywords.contains("door") {
        suggestions.push("The door creaked open, revealing something unexpected.".to_string());
    }
    if keywords.contains("forest") {
        suggestions.push("The forest seemed to whisper secrets to those who listened.".to_string());
    }
    if keywords.contains("love") {
        suggestions.push("A feeling of love filled the air, changing the mood.".to_string());
    }

    // --- Story progression ---
    if paragraphs.len() > 3 {
        suggestions
            .push("The story reached a turning point, and nothing would be the same.".to_string());
    }
    if paragraphs.len() > 7 {
        suggestions
            .push("As the end drew near, the characters reflected on their journey.".to_string());
    }

    // --- Synthesize new suggestions from context ---
    if !keywords.is_empty() && !characters.is_empty() {
        for name in &characters {
            for kw in &keywords {
                suggestions.push(format!(
                    "{name} thought about {kw} and what it meant for their quest."
                ));
            }
        }
    }

    // --- Remove duplicates and limit ---
    suggestions.sort();
    suggestions.dedup();
    suggestions.into_iter().take(num).collect()
}
