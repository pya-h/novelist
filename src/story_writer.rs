use yew::prelude::*;
// use_effect_with_deps is not available in yew 0.21+, use use_effect instead
use crate::story_form::StoryInfo;
use wasm_bindgen_futures::spawn_local;
use gloo_net::http::Request;
use web_sys::HtmlTextAreaElement;

#[derive(Properties, PartialEq)]
pub struct StoryWriterProps {
    pub story_info: StoryInfo,
    pub paragraphs: UseStateHandle<Vec<String>>,
    pub set_paragraphs: UseStateSetter<Vec<String>>,
}

#[function_component(StoryWriter)]
pub fn story_writer(props: &StoryWriterProps) -> Html {
    let input = use_state(|| "".to_string());
    let suggestions = use_state(|| vec!["Loading AI suggestions...".to_string()]);

    // Helper to build prompt from story context
    fn build_prompt(story_info: &StoryInfo, paragraphs: &[String]) -> String {
        let mut prompt = String::new();
        if !story_info.title.trim().is_empty() {
            prompt.push_str(&format!("Title: {}\n", story_info.title));
        }
        if !story_info.genre.trim().is_empty() {
            prompt.push_str(&format!("Genre: {}\n", story_info.genre));
        }
        if !story_info.characters.trim().is_empty() {
            prompt.push_str(&format!("Characters: {}\n", story_info.characters));
        }
        prompt.push_str("Story so far:\n");
        for p in paragraphs {
            prompt.push_str(p);
            prompt.push_str("\n");
        }
        prompt.push_str("\nSuggest the next paragraph for this story.\n");
        prompt
    }

    // Async fetch from Hugging Face Inference API (GPT-2)
    let fetch_suggestions = {
        let suggestions = suggestions.clone();
        let story_info = props.story_info.clone();
        let paragraphs = (*props.paragraphs).clone();
        move || {
            let suggestions = suggestions.clone();
            let prompt = build_prompt(&story_info, &paragraphs);
            spawn_local(async move {
                let api_url = "https://api-inference.huggingface.co/models/gpt2";
                let body = serde_json::json!({"inputs": prompt});
                let mut req = Request::post(api_url)
                    .header("Content-Type", "application/json");
                let req = match req.body(body.to_string()) {
                    Ok(r) => r,
                    Err(_) => {
                        suggestions.set(vec!["[Failed to build request body]".to_string()]);
                        return;
                    }
                };
                let resp = req.send().await;
                match resp {
                    Ok(r) => {
                        let json: serde_json::Value = r.json().await.unwrap_or_default();
                        let mut ai_suggestions = vec![];
                        if let Some(arr) = json.as_array() {
                            for obj in arr {
                                if let Some(txt) = obj.get("generated_text").and_then(|v| v.as_str()) {
                                    // Split into paragraphs if possible
                                    for para in txt.split("\n\n") {
                                        let trimmed = para.trim();
                                        if !trimmed.is_empty() {
                                            ai_suggestions.push(trimmed.to_string());
                                        }
                                    }
                                }
                            }
                        }
                        if ai_suggestions.is_empty() {
                            ai_suggestions.push("[AI did not return suggestions]".to_string());
                        }
                        suggestions.set(ai_suggestions);
                    },
                    Err(_) => {
                        suggestions.set(vec!["[Failed to fetch AI suggestions]".to_string()]);
                    }
                }
            });
        }
    };

    // Fetch suggestions on mount and whenever paragraphs/story_info changes
    {
        let suggestions = suggestions.clone();
        let story_info = props.story_info.clone();
        let paragraphs = (*props.paragraphs).clone();
        use_effect(move || {
            let suggestions = suggestions.clone();
            let story_info = story_info.clone();
            let paragraphs = paragraphs.clone();
            spawn_local(async move {
                let prompt = build_prompt(&story_info, &paragraphs);
                let api_url = "https://api-inference.huggingface.co/models/gpt2";
                let body = serde_json::json!({"inputs": prompt});
                let mut req = Request::post(api_url)
                    .header("Content-Type", "application/json");
                let req = match req.body(body.to_string()) {
                    Ok(r) => r,
                    Err(_) => {
                        suggestions.set(vec!["[Failed to build request body]".to_string()]);
                        return;
                    }
                };
                let resp = req.send().await;
                match resp {
                    Ok(r) => {
                        let json: serde_json::Value = r.json().await.unwrap_or_default();
                        let mut ai_suggestions = vec![];
                        if let Some(arr) = json.as_array() {
                            for obj in arr {
                                if let Some(txt) = obj.get("generated_text").and_then(|v| v.as_str()) {
                                    for para in txt.split("\n\n") {
                                        let trimmed = para.trim();
                                        if !trimmed.is_empty() {
                                            ai_suggestions.push(trimmed.to_string());
                                        }
                                    }
                                }
                            }
                        }
                        if ai_suggestions.is_empty() {
                            ai_suggestions.push("[AI did not return suggestions]".to_string());
                        }
                        suggestions.set(ai_suggestions);
                    },
                    Err(_) => {
                        suggestions.set(vec!["[Failed to fetch AI suggestions]".to_string()]);
                    }
                }
            });
            || ()
        });
    }

    let on_input = {
        let input = input.clone();
        Callback::from(move |e: InputEvent| {
            let textarea: HtmlTextAreaElement = e.target_unchecked_into();
            input.set(textarea.value());
        })
    };

    let on_add_paragraph = {
        let input = input.clone();
        let set_paragraphs = props.set_paragraphs.clone();
        let paragraphs = props.paragraphs.clone();
        Callback::from(move |_| {
            if !input.is_empty() {
                let mut new_paragraphs = (*paragraphs).clone();
                new_paragraphs.push((*input).clone());
                set_paragraphs.set(new_paragraphs);
                input.set("".to_string());
                // Suggestions will auto-refresh due to use_effect
            }
        })
    };

    let on_select_suggestion = {
        let set_paragraphs = props.set_paragraphs.clone();
        let paragraphs = props.paragraphs.clone();
        let suggestions = suggestions.clone();
        Callback::from(move |idx: usize| {
            let mut new_paragraphs = (*paragraphs).clone();
            new_paragraphs.push(suggestions[idx].clone());
            set_paragraphs.set(new_paragraphs);
            // Suggestions will auto-refresh due to use_effect
        })
    };

    html! {
        <div>
            <h2>{ format!("Writing: {}", props.story_info.title) }</h2>
            <div>
                <h3>{"Story so far:"}</h3>
                <div class="story-card">
                    { for props.paragraphs.iter().map(|p| html!{ <p>{p}</p> }) }
                </div>
            </div>
            <div>
                <h3>{"Write the next paragraph:"}</h3>
                <textarea value={(*input).clone()} oninput={on_input.clone()} rows={4} cols={60} />
                <br/>
                <button onclick={on_add_paragraph}>{"Add Paragraph"}</button>
            </div>
            <div>
                <h3>{"Or select a suggestion:"}</h3>
                <ul>
                    { for suggestions.iter().enumerate().map(|(i, s)| {
                        let on_select = {
                            let on_select_suggestion = on_select_suggestion.clone();
                            Callback::from(move |_| on_select_suggestion.emit(i))
                        };
                        html!{
                            <li><button onclick={on_select}>{s}</button></li>
                        }
                    })}
                </ul>
            </div>
        </div>
    }
}
