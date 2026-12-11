use crate::domain::{Story, format_updated, now_ms, text_direction};
use crate::export;
use yew::prelude::*;

/// How long the two-click delete stays armed before it disarms itself.
const DELETE_CONFIRM_MS: u32 = 5_000;

#[derive(Properties, PartialEq)]
pub(crate) struct LibraryProps {
    pub(crate) stories: Vec<Story>,
    pub(crate) on_open: Callback<String>,
    pub(crate) on_delete: Callback<String>,
    pub(crate) on_new: Callback<MouseEvent>,
    pub(crate) on_settings: Callback<MouseEvent>,
    pub(crate) theme: String,
    pub(crate) on_theme: Callback<String>,
}

#[function_component(Library)]
pub(crate) fn library(props: &LibraryProps) -> Html {
    let now = now_ms();
    // a story is only destroyed by the second click, so a stray click cannot
    // lose a novel with no undo
    let pending_delete = use_state(|| None::<String>);
    let export_error = use_state(|| None::<String>);

    let on_delete_click = {
        let pending_delete = pending_delete.clone();
        let on_delete = props.on_delete.clone();
        Callback::from(move |id: String| {
            if (*pending_delete).as_deref() == Some(id.as_str()) {
                pending_delete.set(None);
                on_delete.emit(id);
            } else {
                pending_delete.set(Some(id.clone()));
                let pending_delete = pending_delete.clone();
                gloo_timers::callback::Timeout::new(DELETE_CONFIRM_MS, move || {
                    // disarm only if this story is still the armed one
                    if (*pending_delete).as_deref() == Some(id.as_str()) {
                        pending_delete.set(None);
                    }
                })
                .forget();
            }
        })
    };

    let (next_theme, theme_label, theme_icon) = match props.theme.as_str() {
        "light" => ("dark", "Light", "☀"),
        "dark" => ("system", "Dark", "☾"),
        _ => ("light", "Auto", "◐"),
    };
    let on_theme_click = props.on_theme.reform(move |_| next_theme.to_string());

    html! {
        <div class="view library">
            <header class="topbar">
                <div class="brand-lockup">
                    <span class="brand-mark" aria-hidden="true">{ "N" }</span>
                    <div>
                        <p class="eyebrow">{ "Your private writing room" }</p>
                        <h1 class="brand">{ "Novelist" }</h1>
                    </div>
                </div>
                <div class="topbar-actions">
                    <button
                        type="button"
                        class="btn ghost theme-toggle"
                        onclick={on_theme_click}
                        title={format!("Theme: {theme_label}. Click to change.")}
                        aria-label={format!("Theme: {theme_label} — switch")}
                    >
                        <span aria-hidden="true">{ theme_icon }</span>
                        <span>{ theme_label }</span>
                    </button>
                    <button class="btn ghost" onclick={props.on_settings.clone()}>
                        { "Settings" }
                    </button>
                    <button class="btn primary" onclick={props.on_new.clone()}>
                        { "New story" }
                    </button>
                </div>
            </header>

            if let Some(error) = (*export_error).clone() {
                <div class="error-banner" role="alert">
                    <span>{ error }</span>
                    <button
                        class="btn ghost"
                        onclick={{
                            let export_error = export_error.clone();
                            Callback::from(move |_| export_error.set(None))
                        }}
                    >
                        { "Dismiss" }
                    </button>
                </div>
            }

            if props.stories.is_empty() {
                <div class="empty-state">
                    <div class="empty-art" aria-hidden="true">
                        <span></span><span></span><span></span>
                    </div>
                    <p class="eyebrow">{ "The first page is blank" }</p>
                    <p class="empty-title">{ "What will you tell?" }</p>
                    <p>{ "Create a world, gather your cast, and write one paragraph at a time. Everything stays in this browser." }</p>
                    <button class="btn primary" onclick={props.on_new.clone()}>
                        { "Begin a story" }
                    </button>
                </div>
            } else {
                <div class="card-grid">
                    { for props.stories.iter().map(|story| {
                        let id = story.id.clone();
                        let deleting = (*pending_delete).as_deref() == Some(id.as_str());
                        let on_open_click = props.on_open.clone();
                        let open_id_click = id.clone();
                        let on_open_title = props.on_open.clone();
                        let open_id_title = id.clone();
                        let on_delete = on_delete_click.clone();
                        let delete_id = id;
                        let title = if story.info.title.trim().is_empty() {
                            "Untitled story".to_string()
                        } else {
                            story.info.title.clone()
                        };
                        let title_label = title.clone();
                        let title_dir = text_direction(&title);
                        html! {
                            <article
                                class="card"
                                onclick={Callback::from(move |_| on_open_click.emit(open_id_click.clone()))}
                            >
                                <div class="card-head">
                                    <h2 class="card-title" dir={title_dir}>
                                        <button
                                            type="button"
                                            class="card-title-button"
                                            aria-label={format!("Open {title}")}
                                            onclick={Callback::from(move |e: MouseEvent| {
                                                e.stop_propagation();
                                                on_open_title.emit(open_id_title.clone());
                                            })}
                                        >
                                            { title }
                                        </button>
                                    </h2>
                                    <button
                                        type="button"
                                        class={classes!("btn", "danger", "ghost", deleting.then_some("confirm"))}
                                        aria-label={if deleting {
                                            format!("Confirm deletion of {title_label}")
                                        } else {
                                            format!("Delete {title_label}")
                                        }}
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
                                    <span class="chip static" dir={text_direction(&story.info.genre)}>{ story.info.genre.clone() }</span>
                                }
                                if !story.info.premise.trim().is_empty() {
                                    <p class="card-premise" dir={text_direction(&story.info.premise)}>{ story.info.premise.clone() }</p>
                                }
                                <div class="card-actions">
                                    <button
                                        type="button"
                                        class="btn ghost small"
                                        aria-label={format!("Export {title_label} as Markdown")}
                                        title="Download this story as a Markdown file"
                                        onclick={{
                                            let story = (*story).clone();
                                            let export_error = export_error.clone();
                                            Callback::from(move |e: MouseEvent| {
                                                e.stop_propagation();
                                                match export::download_markdown(&story) {
                                                    Ok(()) => export_error.set(None),
                                                    Err(message) => export_error.set(Some(message)),
                                                }
                                            })
                                        }}
                                    >
                                        { "Export .md" }
                                    </button>
                                    <button
                                        type="button"
                                        class="btn ghost small"
                                        aria-label={format!("Print {title_label} as PDF")}
                                        title="Open a printable page; choose “Save as PDF” in the print dialog"
                                        onclick={{
                                            let story = (*story).clone();
                                            let export_error = export_error.clone();
                                            Callback::from(move |e: MouseEvent| {
                                                e.stop_propagation();
                                                match export::print_story_pdf(&story) {
                                                    Ok(()) => export_error.set(None),
                                                    Err(message) => export_error.set(Some(message)),
                                                }
                                            })
                                        }}
                                    >
                                        { "Print / PDF" }
                                    </button>
                                </div>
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
