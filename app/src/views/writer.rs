use crate::domain::{Story, format_updated, now_ms};
use web_sys::HtmlTextAreaElement;
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct WriterProps {
    pub story: Story,
    pub on_update: Callback<Story>,
    pub on_back: Callback<MouseEvent>,
}

#[function_component(Writer)]
pub fn writer(props: &WriterProps) -> Html {
    let draft = use_state(String::new);

    let on_draft = {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            let area: HtmlTextAreaElement = e.target_unchecked_into();
            draft.set(area.value());
        })
    };

    let on_add = {
        let draft = draft.clone();
        let snapshot = props.story.clone();
        let on_update = props.on_update.clone();
        Callback::from(move |_| {
            let paragraph = (*draft).trim().to_string();
            if paragraph.is_empty() {
                return;
            }
            let mut story = snapshot.clone();
            story.paragraphs.push(paragraph);
            story.touch(now_ms());
            on_update.emit(story);
            draft.set(String::new());
        })
    };

    let title = if props.story.info.title.trim().is_empty() {
        "Untitled story".to_string()
    } else {
        props.story.info.title.clone()
    };
    let now = now_ms();

    html! {
        <div class="view writer">
            <header class="topbar">
                <button class="btn ghost" onclick={props.on_back.clone()}>
                    { "Library" }
                </button>
                <h1 class="brand">{ title }</h1>
                <span class="spacer" />
            </header>

            <div class="writer-meta">
                if !props.story.info.genre.trim().is_empty() {
                    <span class="chip static">{ props.story.info.genre.clone() }</span>
                }
                if !props.story.info.tone.trim().is_empty() {
                    <span class="chip static">{ props.story.info.tone.clone() }</span>
                }
                <span>{ format!("{} words", props.story.word_count()) }</span>
                <span>{ format_updated(now, props.story.updated_at) }</span>
            </div>

            if !props.story.info.premise.trim().is_empty() {
                <p class="writer-premise">{ props.story.info.premise.clone() }</p>
            }

            <section class="reading">
                if props.story.paragraphs.is_empty() {
                    <p class="empty-title">{ "Nothing written yet — start with the first paragraph." }</p>
                } else {
                    { for props.story.paragraphs.iter().map(|p| html! { <p class="paragraph">{ p }</p> }) }
                }
            </section>

            <section class="composer">
                <label for="composer-box">{ "Write the next paragraph" }</label>
                <textarea
                    id="composer-box"
                    rows={5}
                    placeholder="Continue the story…"
                    value={(*draft).clone()}
                    oninput={on_draft}
                />
                <div class="form-actions">
                    <button
                        class="btn primary"
                        onclick={on_add}
                        disabled={draft.trim().is_empty()}
                    >
                        { "Add paragraph" }
                    </button>
                </div>
            </section>
        </div>
    }
}
