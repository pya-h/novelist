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
    // a story is only destroyed by the second click, so a stray click cannot
    // lose a novel with no undo
    let pending_delete = use_state(|| None::<String>);

    let on_delete_click = {
        let pending_delete = pending_delete.clone();
        let on_delete = props.on_delete.clone();
        Callback::from(move |id: String| {
            if (*pending_delete).as_deref() == Some(id.as_str()) {
                pending_delete.set(None);
                on_delete.emit(id);
            } else {
                pending_delete.set(Some(id));
            }
        })
    };

    // Theme toggle disabled for now - will be added in a future iteration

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
                        let deleting = (*pending_delete).as_deref() == Some(id.as_str());
                        let on_open_click = props.on_open.clone();
                        let open_id_click = id.clone();
                        let on_open_key = props.on_open.clone();
                        let open_id_key = id.clone();
                        let on_delete = on_delete_click.clone();
                        let delete_id = id;
                        let title = if story.info.title.trim().is_empty() {
                            "Untitled story".to_string()
                        } else {
                            story.info.title.clone()
                        };
                        html! {
                            <article
                                class="card"
                                role="button"
                                tabindex="0"
                                onclick={Callback::from(move |_| on_open_click.emit(open_id_click.clone()))}
                                onkeydown={Callback::from(move |e: KeyboardEvent| {
                                    // space or enter on the inner delete button must
                                    // not open the card as well
                                    if e.target() == e.current_target()
                                        && (e.key() == "Enter" || e.key() == " ")
                                    {
                                        e.prevent_default();
                                        on_open_key.emit(open_id_key.clone());
                                    }
                                })}
                            >
                                <div class="card-head">
                                    <h2 class="card-title">{ title }</h2>
                                    <button
                                        type="button"
                                        class={classes!("btn", "danger", "ghost", deleting.then_some("confirm"))}
                                        title={if deleting { "Click again to delete this story" } else { "Delete story" }}
                                        onclick={Callback::from(move |e: MouseEvent| {
                                            e.stop_propagation();
                                            on_delete.emit(delete_id.clone());
                                        })}
                                    >
                                        { if deleting { "Confirm?" } else { "Delete" } }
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
