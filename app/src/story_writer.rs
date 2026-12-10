use crate::story_form::StoryInfo;
use web_sys::HtmlTextAreaElement;
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct StoryWriterProps {
    pub story_info: StoryInfo,
    pub paragraphs: UseStateHandle<Vec<String>>,
    pub set_paragraphs: UseStateSetter<Vec<String>>,
}

#[function_component(StoryWriter)]
pub fn story_writer(props: &StoryWriterProps) -> Html {
    let input = use_state(|| "".to_string());
    let suggestions = use_state(Vec::<String>::new);

    // Offline suggestions refresh whenever the story changes.
    {
        let suggestions = suggestions.clone();
        let story_info = props.story_info.clone();
        let paragraphs = (*props.paragraphs).clone();
        use_effect_with((story_info, paragraphs), move |(story_info, paragraphs)| {
            suggestions.set(crate::suggestion_engine::generate_suggestions(
                story_info, paragraphs, 3,
            ));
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
            }
        })
    };

    let on_select_suggestion = {
        let set_paragraphs = props.set_paragraphs.clone();
        let paragraphs = props.paragraphs.clone();
        let suggestions = suggestions.clone();
        Callback::from(move |idx: usize| {
            let mut new_paragraphs = (*paragraphs).clone();
            if let Some(suggestion) = suggestions.get(idx) {
                new_paragraphs.push(suggestion.clone());
                set_paragraphs.set(new_paragraphs);
            }
        })
    };

    let title = if props.story_info.title.trim().is_empty() {
        "Untitled story".to_string()
    } else {
        props.story_info.title.clone()
    };

    html! {
        <div>
            <h2>{ format!("Writing: {}", title) }</h2>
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
