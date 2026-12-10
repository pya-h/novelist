use crate::ai;
use crate::domain::{Settings, Story, clamp_suggestions, format_updated, now_ms};
use crate::{prompt, store, suggestion_engine, summary};
use gloo_timers::callback::Timeout;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::HtmlTextAreaElement;
use yew::prelude::*;

const SUGGEST_DEBOUNCE_MS: u32 = 600;
const COPY_FEEDBACK_MS: u32 = 1_500;

#[derive(Properties, PartialEq)]
pub struct WriterProps {
    pub story: Story,
    pub settings: Settings,
    pub on_update: Callback<Story>,
    pub on_back: Callback<MouseEvent>,
}

#[derive(Clone, PartialEq)]
enum SuggestState {
    Loading,
    Ready { offline: bool, items: Vec<String> },
    Failed { error: String, items: Vec<String> },
}

async fn copy_text(text: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let navigator = window.navigator();
    let Ok(clipboard) = js_sys::Reflect::get(navigator.as_ref(), &JsValue::from_str("clipboard"))
    else {
        return false;
    };
    if !clipboard.is_truthy() {
        return false;
    }
    let Ok(write_text) = js_sys::Reflect::get(&clipboard, &JsValue::from_str("writeText")) else {
        return false;
    };
    if !write_text.is_function() {
        return false;
    }
    JsFuture::from(navigator.clipboard().write_text(text))
        .await
        .is_ok()
}

#[function_component(Writer)]
pub fn writer(props: &WriterProps) -> Html {
    let draft = use_state(|| store::load_draft(&props.story.id));
    let suggestions = use_state(|| SuggestState::Loading);
    let regenerate = use_state(|| 0u32);
    let copied_idx = use_state(|| None::<usize>);
    let copy_failed_idx = use_state(|| None::<usize>);
    let summary_notice = use_state(|| None::<String>);
    let draft_failed = use_state(|| false);
    let seq = use_mut_ref(|| 0u32);

    // Refresh suggestions after each accepted paragraph (debounced) and on
    // settings/regenerate changes; a request id drops stale responses. The
    // rolling story summary refreshes on its own schedule (see `summary`).
    {
        let suggestions = suggestions.clone();
        let summary_notice = summary_notice.clone();
        let seq = seq.clone();
        let on_update = props.on_update.clone();
        let story_snapshot = props.story.clone();
        let deps = (
            props.story.paragraphs.clone(),
            props.settings.clone(),
            *regenerate,
        );
        use_effect_with(deps, move |(paragraphs, settings, _)| {
            let my = {
                let mut guard = seq.borrow_mut();
                *guard += 1;
                *guard
            };
            suggestions.set(SuggestState::Loading);
            summary_notice.set(None);

            let suggestions = suggestions.clone();
            let summary_notice = summary_notice.clone();
            let seq = seq.clone();
            let on_update = on_update.clone();
            let story_snapshot = story_snapshot.clone();
            let info = story_snapshot.info.clone();
            let summary = story_snapshot.summary.clone();
            let paragraphs = paragraphs.clone();
            let settings = settings.clone();
            let handle = Timeout::new(SUGGEST_DEBOUNCE_MS, move || {
                let num = clamp_suggestions(settings.num_suggestions);

                // Rolling summary: lazy first, then every 4th paragraph, and
                // only when an AI provider is actually configured.
                if !settings.api_key.trim().is_empty()
                    && summary::summary_due(
                        &story_snapshot.summary,
                        story_snapshot.summary_at,
                        &paragraphs,
                        prompt::CONTEXT_CHAR_LIMIT,
                    )
                {
                    let summary_seq = seq.clone();
                    let summary_notice = summary_notice.clone();
                    let summary_story = story_snapshot.clone();
                    let summary_update = on_update.clone();
                    let summary_settings = settings.clone();
                    let summary_paragraphs = paragraphs.clone();
                    spawn_local(async move {
                        let (system, user) = summary::build_summary_request(
                            &summary_story.info,
                            &summary_paragraphs,
                            &summary_story.summary,
                        );
                        match ai::chat(&summary_settings, &system, &user).await {
                            Ok(text) => {
                                if *summary_seq.borrow() != my {
                                    return;
                                }
                                let mut updated = summary_story.clone();
                                updated.summary = summary::clamp_summary(&text);
                                updated.summary_at = summary_paragraphs.len();
                                summary_update.emit(updated);
                                summary_notice.set(None);
                            }
                            Err(_) => {
                                if *summary_seq.borrow() != my {
                                    return;
                                }
                                // keep the old summary, but pace retries by paragraphs
                                let mut updated = summary_story.clone();
                                updated.summary_at = summary_paragraphs.len();
                                summary_update.emit(updated);
                                summary_notice.set(Some(
                                    "Story summary refresh failed — keeping the previous summary."
                                        .to_string(),
                                ));
                            }
                        }
                    });
                }

                spawn_local(async move {
                    let offline =
                        || suggestion_engine::generate_suggestions(&info, &paragraphs, num);
                    let is_stale = || *seq.borrow() != my;

                    if settings.api_key.trim().is_empty() {
                        if !is_stale() {
                            suggestions.set(SuggestState::Ready {
                                offline: true,
                                items: offline(),
                            });
                        }
                        return;
                    }

                    let user = prompt::build_user_prompt(&info, &summary, &paragraphs, num);
                    match ai::chat(&settings, prompt::build_system_prompt(), &user).await {
                        Ok(text) => {
                            if is_stale() {
                                return;
                            }
                            match prompt::extract_suggestions(&text) {
                                Some(items) => suggestions.set(SuggestState::Ready {
                                    offline: false,
                                    items: items.into_iter().take(num).collect(),
                                }),
                                None => suggestions.set(SuggestState::Failed {
                                    error: "The AI reply could not be parsed into suggestions."
                                        .to_string(),
                                    items: offline(),
                                }),
                            }
                        }
                        Err(e) => {
                            if !is_stale() {
                                suggestions.set(SuggestState::Failed {
                                    error: e.message(),
                                    items: offline(),
                                });
                            }
                        }
                    }
                });
            });
            move || {
                handle.cancel();
            }
        });
    }

    let on_draft = {
        let draft = draft.clone();
        let draft_failed = draft_failed.clone();
        let story_id = props.story.id.clone();
        Callback::from(move |e: InputEvent| {
            let area: HtmlTextAreaElement = e.target_unchecked_into();
            let value = area.value();
            // written through immediately: a reload must not lose the sentence
            draft_failed.set(store::save_draft(&story_id, &value).is_err());
            draft.set(value);
        })
    };

    let append_paragraph = {
        let draft = draft.clone();
        let draft_failed = draft_failed.clone();
        let snapshot = props.story.clone();
        let suggestions = suggestions.clone();
        let on_update = props.on_update.clone();
        let story_id = props.story.id.clone();
        move |text: String| {
            let text = text.trim().to_string();
            if text.is_empty() {
                return;
            }
            let mut story = snapshot.clone();
            story.paragraphs.push(text);
            story.touch(now_ms());
            suggestions.set(SuggestState::Loading);
            on_update.emit(story);
            draft_failed.set(store::save_draft(&story_id, "").is_err());
            draft.set(String::new());
        }
    };

    let on_add = {
        let append = append_paragraph.clone();
        let draft = draft.clone();
        Callback::from(move |_| append((*draft).clone()))
    };

    let on_keydown = {
        let append = append_paragraph.clone();
        let draft = draft.clone();
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" && (e.ctrl_key() || e.meta_key()) {
                e.prevent_default();
                append((*draft).clone());
            }
        })
    };

    let on_regenerate = {
        let regenerate = regenerate.clone();
        Callback::from(move |_| regenerate.set(*regenerate + 1))
    };

    let on_copy = {
        let copied_idx = copied_idx.clone();
        let copy_failed_idx = copy_failed_idx.clone();
        Callback::from(move |(idx, text): (usize, String)| {
            let copied_idx = copied_idx.clone();
            let copy_failed_idx = copy_failed_idx.clone();
            spawn_local(async move {
                let succeeded = copy_text(&text).await;
                copied_idx.set(if succeeded { Some(idx) } else { None });
                copy_failed_idx.set(if succeeded { None } else { Some(idx) });

                let copied_idx = copied_idx.clone();
                let copy_failed_idx = copy_failed_idx.clone();
                Timeout::new(COPY_FEEDBACK_MS, move || {
                    // a second copy must not have its feedback cleared by the first timer
                    if *copied_idx == Some(idx) {
                        copied_idx.set(None);
                    }
                    if *copy_failed_idx == Some(idx) {
                        copy_failed_idx.set(None);
                    }
                })
                .forget();
            });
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
            <header class="topbar writer-topbar">
                <button class="btn ghost back-btn" onclick={props.on_back.clone()}>
                    <span aria-hidden="true">{ "←" }</span>
                    { "Library" }
                </button>
                <div class="writer-title-block">
                    <p class="eyebrow">{ "Your story" }</p>
                    <h1 class="brand">{ title }</h1>
                </div>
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

            if let Some(notice) = (*summary_notice).clone() {
                <p class="hint summary-notice" role="status">{ notice }</p>
            }

            if *draft_failed {
                <p class="hint summary-notice" role="alert">
                    { "Your in-progress draft could not be saved in this browser; keep this page open or copy your text." }
                </p>
            }

            <div class="writer-layout">
                <div class="writer-main">
                    <section class="reading" aria-label="Story so far">
                        if props.story.paragraphs.is_empty() {
                            <div class="reading-empty">
                                <p class="empty-title">{ "Nothing written yet." }</p>
                                <p>{ "Start with a small moment. The story only has to begin once." }</p>
                            </div>
                        } else {
                            { for props.story.paragraphs.iter().map(|p| html! { <p class="paragraph">{ p }</p> }) }
                        }
                    </section>

                    <section class="composer">
                        <div class="composer-head">
                            <label for="composer-box">{ "Write the next paragraph" }</label>
                            <span class="word-hint">{ format!("{} words", draft.split_whitespace().count()) }</span>
                        </div>
                        <textarea
                            id="composer-box"
                            rows={6}
                            placeholder="Continue the story…"
                            value={(*draft).clone()}
                            oninput={on_draft}
                            onkeydown={on_keydown}
                        />
                        <div class="composer-footer">
                            <p class="hint shortcut-hint">
                                { "Ctrl/⌘ + Enter to add · drafts save automatically" }
                            </p>
                            <button
                                class="btn primary"
                                onclick={on_add}
                                disabled={draft.trim().is_empty()}
                            >
                                { "Add paragraph" }
                                <span aria-hidden="true">{ "→" }</span>
                            </button>
                        </div>
                    </section>
                </div>

                <aside class="writer-rail" aria-label="Suggestions">
                    { match &*suggestions {
                        SuggestState::Loading => html! {
                            <section class="suggestions">
                                <div class="suggest-head">
                                    <h3>{ "Suggestions" }</h3>
                                    <span class="thinking" aria-hidden="true"></span>
                                </div>
                                <div class="suggest-grid">
                                    { for (0..clamp_suggestions(props.settings.num_suggestions))
                                        .map(|_| html! { <div class="skeleton card-skeleton" /> }) }
                                </div>
                            </section>
                        },
                        SuggestState::Ready { offline, items } => html! {
                            <SuggestList
                                items={items.clone()}
                                offline={*offline}
                                error={None::<String>}
                                copied_idx={*copied_idx}
                                copy_failed_idx={*copy_failed_idx}
                                on_accept={Callback::from({
                                    let append = append_paragraph.clone();
                                    move |text: String| append(text)
                                })}
                                on_copy={on_copy.clone()}
                                on_regenerate={on_regenerate.clone()}
                            />
                        },
                        SuggestState::Failed { error, items } => html! {
                            <SuggestList
                                items={items.clone()}
                                offline={true}
                                error={Some(error.clone())}
                                copied_idx={*copied_idx}
                                copy_failed_idx={*copy_failed_idx}
                                on_accept={Callback::from({
                                    let append = append_paragraph.clone();
                                    move |text: String| append(text)
                                })}
                                on_copy={on_copy.clone()}
                                on_regenerate={on_regenerate.clone()}
                            />
                        },
                    } }
                </aside>
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct SuggestListProps {
    pub items: Vec<String>,
    pub offline: bool,
    pub error: Option<String>,
    pub copied_idx: Option<usize>,
    pub copy_failed_idx: Option<usize>,
    pub on_accept: Callback<String>,
    pub on_copy: Callback<(usize, String)>,
    pub on_regenerate: Callback<MouseEvent>,
}

#[function_component(SuggestList)]
pub fn suggest_list(props: &SuggestListProps) -> Html {
    let source = if props.offline { "offline" } else { "AI" };

    html! {
        <section class="suggestions">
            <div class="suggest-head">
                <h3>{ "Suggestions" }</h3>
                <span class={classes!("badge", props.offline.then_some("offline"))}>
                    { source }
                </span>
                <button class="btn ghost" onclick={props.on_regenerate.clone()}>
                    { "Regenerate" }
                </button>
            </div>

            if let Some(error) = &props.error {
                <div class="error-banner" role="alert">
                    <span>{ error.clone() }</span>
                    <button class="btn ghost" onclick={props.on_regenerate.clone()}>
                        { "Retry" }
                    </button>
                </div>
            }

            if props.items.is_empty() {
                <p class="hint">{ "No suggestions were produced — write a paragraph yourself or hit Regenerate." }</p>
            } else {
                <div class="suggest-grid">
                    { for props.items.iter().enumerate().map(|(i, text)| {
                        let accept = props.on_accept.clone();
                        let copy = props.on_copy.clone();
                        let text_for_accept = text.clone();
                        let text_for_copy = text.clone();
                        let copied = props.copied_idx == Some(i);
                        let copy_failed = props.copy_failed_idx == Some(i);
                        html! {
                            <article class="suggest-card">
                                <div class="suggest-card-head">
                                    <span class="suggest-number" aria-hidden="true">{ format!("{:02}", i + 1) }</span>
                                    <span class="suggest-kicker">{ "Continuation" }</span>
                                </div>
                                <p class="suggest-text">{ text.clone() }</p>
                                <div class="suggest-actions">
                                    <button
                                        class="btn primary"
                                        onclick={Callback::from(move |_| accept.emit(text_for_accept.clone()))}
                                    >
                                        { "Use this" }
                                    </button>
                                    <button
                                        class="btn ghost"
                                        onclick={Callback::from(move |_| copy.emit((i, text_for_copy.clone())))}
                                        aria-live="polite"
                                    >
                                        { if copied { "Copied!" } else if copy_failed { "Copy failed" } else { "Copy" } }
                                    </button>
                                </div>
                            </article>
                        }
                    })}
                </div>
            }
        </section>
    }
}
