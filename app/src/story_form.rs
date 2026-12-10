use serde::{Deserialize, Serialize};
use web_sys::HtmlInputElement;
use yew::prelude::*;

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct StoryInfo {
    pub genre: String,
    pub characters: String,
    pub title: String,
}

#[derive(Properties, PartialEq)]
pub struct StoryFormProps {
    pub on_submit: Callback<Option<StoryInfo>>,
}

#[function_component(StoryForm)]
pub fn story_form(props: &StoryFormProps) -> Html {
    let genre = use_state(|| "".to_string());
    let characters = use_state(|| "".to_string());
    let title = use_state(|| "".to_string());

    let onsubmit = {
        let genre = genre.clone();
        let characters = characters.clone();
        let title = title.clone();
        let on_submit = props.on_submit.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let info = StoryInfo {
                genre: (*genre).clone(),
                characters: (*characters).clone(),
                title: (*title).clone(),
            };
            on_submit.emit(Some(info));
        })
    };

    html! {
        <form class="story-form" onsubmit={onsubmit}>
            <label>{"Title (optional): "}</label>
            <input value={(*title).clone()} oninput={{
                let title = title.clone();
                Callback::from(move |e: InputEvent| {
                    let input: HtmlInputElement = e.target_unchecked_into();
                    title.set(input.value());
                })
            }} />
            <label>{"Genre (optional): "}</label>
            <input value={(*genre).clone()} oninput={{
                let genre = genre.clone();
                Callback::from(move |e: InputEvent| {
                    let input: HtmlInputElement = e.target_unchecked_into();
                    genre.set(input.value());
                })
            }} />
            <label>{"Characters (optional, comma separated): "}</label>
            <input value={(*characters).clone()} oninput={{
                let characters = characters.clone();
                Callback::from(move |e: InputEvent| {
                    let input: HtmlInputElement = e.target_unchecked_into();
                    characters.set(input.value());
                })
            }} />
            <button type="submit">{"Start Writing"}</button>
        </form>
    }
}
