use crate::domain::{Story, format_updated, now_ms};
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct LibraryProps {
    pub stories: Vec<Story>,
    pub on_open: Callback<String>,
    pub on_delete: Callback<String>,
    pub on_new: Callback<MouseEvent>,
    pub on_settings: Callback<MouseEvent>,
}

#[function_component(Library)]
pub fn library(props: &LibraryProps) -> Html {
    let now = now_ms();

    html! {
        <div class="view library">
            <header class="topbar">
                <h1 class="brand">{ "Novelist" }</h1>
                <button class="btn ghost" onclick={props.on_settings.clone()}>
                    { "Settings" }
                </button>
                <button class="btn primary" onclick={props.on_new.clone()}>
                    { "New story" }
                </button>
            </header>

            if props.stories.is_empty() {
                <div class="empty-state">
                    <p class="empty-title">{ "No stories yet." }</p>
                    <p>{ "Start your first one — the app keeps everything in this browser." }</p>
                </div>
            } else {
                <div class="card-grid">
                    { for props.stories.iter().map(|story| {
                        let id = story.id.clone();
                        let open_id = id.clone();
                        let delete_id = id.clone();
                        let on_open = props.on_open.clone();
                        let on_delete = props.on_delete.clone();
                        let title = if story.info.title.trim().is_empty() {
                            "Untitled story".to_string()
                        } else {
                            story.info.title.clone()
                        };
                        html! {
                            <article
                                class="card"
                                onclick={Callback::from(move |_| on_open.emit(open_id.clone()))}
                            >
                                <div class="card-head">
                                    <h2 class="card-title">{ title }</h2>
                                    <button
                                        class="btn danger ghost"
                                        title="Delete story"
                                        onclick={Callback::from(move |e: MouseEvent| {
                                            e.stop_propagation();
                                            on_delete.emit(delete_id.clone());
                                        })}
                                    >
                                        { "Delete" }
                                    </button>
                                </div>
                                if !story.info.genre.trim().is_empty() {
                                    <span class="chip static">{ story.info.genre.clone() }</span>
                                }
                                if !story.info.premise.trim().is_empty() {
                                    <p class="card-premise">{ story.info.premise.clone() }</p>
                                }
                                <footer class="card-meta">
                                    <span>{ format!("{} words", story.word_count()) }</span>
                                    <span>{ format_updated(now, story.updated_at) }</span>
                                </footer>
                            </article>
                        }
                    })}
                </div>
            }
        </div>
    }
}
