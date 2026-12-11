use crate::domain::{StoryInfo, text_direction};
use web_sys::{HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement};
use yew::prelude::*;

const GENRES: [&str; 8] = [
    "Mystery",
    "Fantasy",
    "Romance",
    "Science Fiction",
    "Horror",
    "Literary",
    "Thriller",
    "Historical",
];

const TONES: [&str; 6] = ["Neutral", "Warm", "Dark", "Humorous", "Epic", "Intimate"];

#[derive(Properties, PartialEq)]
pub(crate) struct SetupProps {
    pub(crate) on_create: Callback<StoryInfo>,
    pub(crate) on_cancel: Callback<MouseEvent>,
}

#[function_component(Setup)]
pub(crate) fn setup(props: &SetupProps) -> Html {
    let title = use_state(String::new);
    let author = use_state(String::new);
    let genre = use_state(String::new);
    let premise = use_state(String::new);
    let tone = use_state(|| TONES[0].to_string());
    let characters = use_state(Vec::<String>::new);
    let new_character = use_state(String::new);

    let on_title = input_callback(&title);
    let on_author = input_callback(&author);
    let on_premise = textarea_callback(&premise);
    let on_genre_chip = {
        let genre = genre.clone();
        Callback::from(move |g: String| {
            genre.set(if *genre == g { String::new() } else { g });
        })
    };
    let on_tone = {
        let tone = tone.clone();
        Callback::from(move |e: web_sys::Event| {
            let select: HtmlSelectElement = e.target_unchecked_into();
            tone.set(select.value());
        })
    };
    let on_new_character = input_callback(&new_character);
    let add_character = {
        let characters = characters.clone();
        let new_character = new_character.clone();
        Callback::from(move |_: ()| {
            let name = (*new_character).trim().to_string();
            if name.is_empty() {
                return;
            }
            let mut list = (*characters).clone();
            if !list.contains(&name) {
                list.push(name);
                characters.set(list);
            }
            new_character.set(String::new());
        })
    };
    let on_add_character = add_character.reform(|_: MouseEvent| ());
    let on_character_keydown = {
        let add_character = add_character.clone();
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" {
                e.prevent_default();
                add_character.emit(());
            }
        })
    };
    let on_remove_character = {
        let characters = characters.clone();
        Callback::from(move |name: String| {
            let list: Vec<String> = (*characters)
                .iter()
                .filter(|c| **c != name)
                .cloned()
                .collect();
            characters.set(list);
        })
    };

    let on_submit = {
        let title = title.clone();
        let author = author.clone();
        let genre = genre.clone();
        let premise = premise.clone();
        let tone = tone.clone();
        let characters = characters.clone();
        let on_create = props.on_create.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            on_create.emit(StoryInfo {
                title: (*title).trim().to_string(),
                author: (*author).trim().to_string(),
                genre: (*genre).clone(),
                premise: (*premise).trim().to_string(),
                characters: (*characters).clone(),
                tone: (*tone).clone(),
            });
        })
    };

    html! {
        <div class="view setup">
            <header class="topbar">
                <button class="btn ghost" onclick={props.on_cancel.clone()}>
                    { "Back" }
                </button>
                <h1 class="brand">{ "New story" }</h1>
                <span class="spacer" />
            </header>

            <form class="setup-form" onsubmit={on_submit}>
                <p class="eyebrow">{ "A new story" }</p>
                <div class="field">
                    <label for="setup-title">{ "Title" }</label>
                    <input
                        id="setup-title"
                        placeholder="e.g. The Locked Room"
                        dir={text_direction(&title)}
                        value={(*title).clone()}
                        oninput={on_title}
                    />
                </div>

                <div class="field">
                    <label for="setup-author">{ "Author name" }</label>
                    <input
                        id="setup-author"
                        placeholder="e.g. AuthorName"
                        dir={text_direction(&author)}
                        value={(*author).clone()}
                        oninput={on_author}
                    />
                </div>

                <div class="field">
                    <span class="field-label" id="genre-label">{ "Genre" }</span>
                    <div class="chip-row" role="group" aria-labelledby="genre-label">
                        { for GENRES.iter().map(|g| {
                            let selected = *genre == *g;
                            let on_click = on_genre_chip.reform(move |_| (*g).to_string());
                            html! {
                                <button
                                    type="button"
                                    class={classes!("chip", selected.then_some("selected"))}
                                    aria-pressed={selected.to_string()}
                                    onclick={on_click}
                                >
                                    { *g }
                                </button>
                            }
                        })}
                    </div>
                </div>

                <div class="field">
                    <label for="setup-premise">{ "Premise" }</label>
                    <textarea
                        id="setup-premise"
                        rows={4}
                        dir={text_direction(&premise)}
                        placeholder="What is this story about?"
                        value={(*premise).clone()}
                        oninput={on_premise}
                    />
                </div>

                <div class="field">
                    <label for="setup-character">{ "Characters" }</label>
                    <div class="input-add">
                        <input
                            id="setup-character"
                            dir={text_direction(&new_character)}
                            placeholder="Add a character name"
                            value={(*new_character).clone()}
                            oninput={on_new_character}
                            onkeydown={on_character_keydown}
                        />
                        <button
                            type="button"
                            class="btn ghost"
                            onclick={on_add_character}
                            disabled={new_character.trim().is_empty()}
                        >
                            { "Add" }
                        </button>
                    </div>
                    if !characters.is_empty() {
                        <div class="chip-row">
                            { for characters.iter().map(|c| {
                                let name = c.clone();
                                let on_remove = on_remove_character.reform(move |_| name.clone());
                                html! {
                                    <span class="chip removable" dir={text_direction(c)}>
                                        { c.clone() }
                                        <button
                                            type="button"
                                            class="chip-x"
                                            aria-label={format!("Remove {c}")}
                                            onclick={on_remove}
                                        >
                                            { "×" }
                                        </button>
                                    </span>
                                }
                            })}
                        </div>
                    }
                </div>

                <div class="field">
                    <label for="setup-tone">{ "Tone" }</label>
                    <select id="setup-tone" value={(*tone).clone()} onchange={on_tone}>
                        { for TONES.iter().map(|t| {
                            html! { <option value={t.to_string()} selected={*tone == *t}>{ *t }</option> }
                        })}
                    </select>
                </div>

                <div class="form-actions">
                    <button type="submit" class="btn primary">{ "Start writing" }</button>
                </div>
            </form>
        </div>
    }
}

fn input_callback(state: &UseStateHandle<String>) -> Callback<InputEvent> {
    let state = state.clone();
    Callback::from(move |e: InputEvent| {
        let input: HtmlInputElement = e.target_unchecked_into();
        state.set(input.value());
    })
}

fn textarea_callback(state: &UseStateHandle<String>) -> Callback<InputEvent> {
    let state = state.clone();
    Callback::from(move |e: InputEvent| {
        let area: HtmlTextAreaElement = e.target_unchecked_into();
        state.set(area.value());
    })
}
