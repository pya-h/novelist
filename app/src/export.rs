use crate::domain::{Story, text_direction};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

/// Short filename stem derived from the title: alphanumerics survive (any
/// script), everything else collapses into single dashes.
pub fn file_stem(story: &Story) -> String {
    let title = story.info.title.trim();
    let source = if title.is_empty() {
        "untitled-story"
    } else {
        title
    };
    let mut stem = String::new();
    let mut dash = false;
    for ch in source.chars() {
        if ch.is_alphanumeric() {
            stem.extend(ch.to_lowercase());
            dash = false;
        } else if !dash && !stem.is_empty() {
            stem.push('-');
            dash = true;
        }
    }
    let stem = stem.trim_matches('-').to_string();
    if stem.is_empty() {
        return "story".to_string();
    }
    let stem: String = stem.chars().take(60).collect();
    stem.trim_matches('-').to_string()
}

/// The whole story as a portable Markdown document.
pub fn story_markdown(story: &Story) -> String {
    let title = if story.info.title.trim().is_empty() {
        "Untitled story"
    } else {
        story.info.title.trim()
    };
    let mut out = format!("# {title}\n\n");

    let mut meta: Vec<&str> = Vec::new();
    if !story.info.genre.trim().is_empty() {
        meta.push(story.info.genre.trim());
    }
    if !story.info.tone.trim().is_empty() {
        meta.push(story.info.tone.trim());
    }
    if !meta.is_empty() {
        out.push_str(&format!("*{}*\n\n", meta.join(" · ")));
    }
    if !story.info.premise.trim().is_empty() {
        out.push_str(&format!("> {}\n\n", story.info.premise.trim()));
    }
    if !story.info.characters.is_empty() {
        out.push_str(&format!(
            "**Characters:** {}\n\n",
            story.info.characters.join(", ")
        ));
    }

    out.push_str("---\n\n");
    for paragraph in &story.paragraphs {
        out.push_str(paragraph.trim());
        out.push_str("\n\n");
    }
    out.push_str(&format!(
        "---\n\n*{} words · exported from Novelist*\n",
        story.word_count()
    ));
    out
}

pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// A self-contained printable page. The browser's own "Save as PDF" target
/// lays out every script and font correctly, which a hand-rolled PDF writer
/// could not do for RTL text without embedding fonts.
pub fn print_html(story: &Story) -> String {
    let title = if story.info.title.trim().is_empty() {
        "Untitled story"
    } else {
        story.info.title.trim()
    };
    let mut body = String::new();
    body.push_str(&format!("<h1>{}</h1>\n", escape_html(title)));
    let mut meta: Vec<&str> = Vec::new();
    if !story.info.genre.trim().is_empty() {
        meta.push(story.info.genre.trim());
    }
    if !story.info.tone.trim().is_empty() {
        meta.push(story.info.tone.trim());
    }
    if !meta.is_empty() {
        body.push_str(&format!(
            "<p class=\"meta\">{}</p>\n",
            escape_html(&meta.join(" · "))
        ));
    }
    if !story.info.premise.trim().is_empty() {
        body.push_str(&format!(
            "<p class=\"premise\">{}</p>\n",
            escape_html(story.info.premise.trim())
        ));
    }
    for paragraph in &story.paragraphs {
        body.push_str(&format!(
            "<p dir=\"{}\">{}</p>\n",
            text_direction(paragraph),
            escape_html(paragraph)
        ));
    }
    if story.paragraphs.is_empty() {
        body.push_str("<p class=\"meta\">This story has no paragraphs yet.</p>\n");
    }

    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>{title}</title>\n<style>\n\
         @page {{ margin: 22mm 18mm; }}\n\
         html {{ color: #2b241c; background: #fff; }}\n\
         body {{ margin: 0; font-family: Georgia, 'Iowan Old Style', 'Palatino Linotype', 'Noto Naskh Arabic', serif;\n\
                font-size: 12pt; line-height: 1.75; }}\n\
         h1 {{ margin: 0 0 0.4em; font-size: 24pt; line-height: 1.2; }}\n\
         .meta {{ margin: 0 0 1.6em; color: #6b5f52; font-size: 10pt; font-style: italic; }}\n\
         .premise {{ margin: 0 0 2em; padding-left: 1em; border-left: 2px solid #b07a5e; color: #4d4339; }}\n\
         p {{ margin: 0 0 1em; orphans: 2; widows: 2; }}\n\
         p[dir='rtl'] {{ text-align: right; }}\n\
         </style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        title = escape_html(title),
    )
}

#[cfg(target_arch = "wasm32")]
fn blob_download(content: &str, filename: &str, mime: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "No browser window.".to_string())?;
    let document = window
        .document()
        .ok_or_else(|| "No browser document.".to_string())?;

    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(content));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
        .map_err(|e| format!("Could not build the file: {e:?}"))?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|e| format!("Could not create the download link: {e:?}"))?;

    let anchor: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(|e| format!("Could not create the download link: {e:?}"))?
        .unchecked_into();
    anchor.set_href(&url);
    anchor.set_download(filename);
    if let Some(body) = document.body() {
        let _ = body.append_child(&anchor);
    }
    anchor.click();
    anchor.remove();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn blob_download(_content: &str, _filename: &str, _mime: &str) -> Result<(), String> {
    Ok(())
}

pub fn download_markdown(story: &Story) -> Result<(), String> {
    blob_download(
        &story_markdown(story),
        &format!("{}.md", file_stem(story)),
        "text/markdown;charset=utf-8",
    )
}

#[cfg(target_arch = "wasm32")]
pub fn print_story_pdf(story: &Story) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "No browser window.".to_string())?;
    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(&print_html(story)));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("text/html;charset=utf-8");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
        .map_err(|e| format!("Could not build the print page: {e:?}"))?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|e| format!("Could not open the print page: {e:?}"))?;

    let print_window = window
        .open_with_url_and_target(&url, "_blank")
        .map_err(|e| format!("Could not open the print window: {e:?}"))?
        .ok_or_else(|| "The print window was blocked. Allow pop-ups and try again.".to_string())?;

    // The blob URL must stay alive until the new page has loaded, and the
    // dialog should wait for its layout.
    let revoke_url = url.clone();
    gloo_timers::callback::Timeout::new(15_000, move || {
        let _ = web_sys::Url::revoke_object_url(&revoke_url);
    })
    .forget();
    gloo_timers::callback::Timeout::new(700, move || {
        let _ = print_window.focus();
        let _ = print_window.print();
    })
    .forget();
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn print_story_pdf(_story: &Story) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::StoryInfo;

    fn story() -> Story {
        let mut story = Story::new(
            StoryInfo {
                title: "The Locked Room!".to_string(),
                author: String::new(),
                genre: "Mystery".to_string(),
                premise: "A detective <investigates> & waits.".to_string(),
                characters: vec!["Mara".to_string()],
                tone: "Dark".to_string(),
            },
            1.0,
        );
        story.paragraphs = vec!["The door was locked.".to_string(), "سلام دنیا".to_string()];
        story
    }

    #[test]
    fn file_stem_is_slugged_and_safe() {
        let mut s = story();
        assert_eq!(file_stem(&s), "the-locked-room");
        s.info.title = "  ".to_string();
        assert_eq!(file_stem(&s), "untitled-story");
        s.info.title = "!!!".to_string();
        assert_eq!(file_stem(&s), "story");
        s.info.title = "a".repeat(200);
        assert!(file_stem(&s).chars().count() <= 60);
        // Non-Latin titles survive because every script's letters are kept.
        s.info.title = "داستان گمشده".to_string();
        assert_eq!(file_stem(&s), "داستان-گمشده");
    }

    #[test]
    fn markdown_contains_metadata_and_every_paragraph() {
        let md = story_markdown(&story());
        assert!(md.starts_with("# The Locked Room!\n"));
        assert!(md.contains("*Mystery · Dark*"));
        assert!(md.contains("> A detective <investigates> & waits."));
        assert!(md.contains("**Characters:** Mara"));
        assert!(md.contains("The door was locked."));
        assert!(md.contains("سلام دنیا"));
        assert!(md.contains("words · exported from Novelist"));
    }

    #[test]
    fn markdown_handles_an_empty_story() {
        let mut s = story();
        s.info = StoryInfo::default();
        s.paragraphs.clear();
        let md = story_markdown(&s);
        assert!(md.starts_with("# Untitled story\n"));
        assert!(md.contains("0 words"));
    }

    #[test]
    fn print_html_escapes_text_and_sets_paragraph_direction() {
        let html = print_html(&story());
        assert!(html.contains("A detective &lt;investigates&gt; &amp; waits."));
        assert!(html.contains("<p dir=\"ltr\">The door was locked.</p>"));
        assert!(html.contains("<p dir=\"rtl\">سلام دنیا</p>"));
        assert!(html.contains("@page"));
        assert!(html.contains("<!DOCTYPE html>"));
        // Story text can never inject markup.
        assert!(!html.contains("<investigates>"));
    }

    #[test]
    fn escape_html_covers_all_specials() {
        assert_eq!(
            escape_html("<a href=\"x\">&'"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
        assert_eq!(escape_html("plain"), "plain");
    }
}
