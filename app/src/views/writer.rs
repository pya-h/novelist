use crate::ai::{self, StreamDelta};
use crate::domain::{
    Appearance, MAX_SUGGESTIONS, MAX_WORDS_CEIL, MIN_SUGGESTIONS, MIN_WORD_RANGE_GAP,
    MIN_WORDS_CEIL, MIN_WORDS_FLOOR, STYLES, Settings, Story, WORD_STEP, clamp_suggestions,
    format_updated, now_ms, style_label, text_direction,
};
use crate::views::controls::Segmented;
use crate::{prompt, store, suggestion_engine, summary};
use gloo_timers::callback::{Interval, Timeout};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::HtmlTextAreaElement;
use yew::prelude::*;

const SUGGEST_DEBOUNCE_MS: u32 = 600;
const COPY_FEEDBACK_MS: u32 = 1_500;
/// Reasoning is streamed into the UI, but a rambling model must not grow it
/// without bound.
const REASONING_CHAR_LIMIT: usize = 2_400;

#[derive(Properties, PartialEq)]
pub(crate) struct WriterProps {
    pub(crate) story: Story,
    pub(crate) settings: Settings,
    pub(crate) appearance: Appearance,
    pub(crate) on_appearance: Callback<Appearance>,
    pub(crate) on_settings: Callback<Settings>,
    pub(crate) on_update: Callback<Story>,
    /// `(story id, summary, summary_at)`: merged into the current stored story
    /// by the app, so a late summary can never resurrect a superseded story.
    pub(crate) on_summary: Callback<(String, String, usize)>,
    pub(crate) on_back: Callback<MouseEvent>,
}

#[derive(Clone, PartialEq)]
enum SuggestState {
    Loading,
    /// Tokens are still arriving: completed items plus the sentence being
    /// written, and whatever reasoning the model chose to share.
    Streaming {
        items: Vec<String>,
        partial: Option<String>,
        reasoning: String,
    },
    Ready {
        offline: bool,
        items: Vec<String>,
    },
    Failed {
        error: String,
        items: Vec<String>,
    },
}

fn confirm_dialog(message: &str) -> bool {
    web_sys::window()
        .and_then(|window| window.confirm_with_message(message).ok())
        .unwrap_or(false)
}

fn confirm_replace_draft() -> bool {
    confirm_dialog("Replace the current input with this draft? Choose Cancel to keep it.")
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
    // call the function we just checked, on the object it belongs to; the typed
    // getter can be undefined where a clipboard exists but is not surfaced
    let write_text_fn = js_sys::Function::from(write_text);
    let Ok(promise) = write_text_fn.call1(&clipboard, &JsValue::from_str(text)) else {
        return false;
    };
    let promise: js_sys::Promise = promise.unchecked_into();
    JsFuture::from(promise).await.is_ok()
}

/// Keeps only the tail of a growing reasoning text, so the panel always shows
/// the latest thought and memory stays bounded.
fn push_reasoning(buffer: &mut String, chunk: &str) {
    buffer.push_str(chunk);
    let count = buffer.chars().count();
    if count > REASONING_CHAR_LIMIT {
        *buffer = buffer
            .chars()
            .skip(count - REASONING_CHAR_LIMIT)
            .collect::<String>();
    }
}

#[function_component(Writer)]
pub(crate) fn writer(props: &WriterProps) -> Html {
    let draft = use_state(|| store::load_draft(&props.story.id));
    let suggestions = use_state(|| SuggestState::Loading);
    let regenerate = use_state(|| 0u32);
    let summary_refresh = use_state(|| false);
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
        let summary_refresh = summary_refresh.clone();
        let seq = seq.clone();
        let on_summary = props.on_summary.clone();
        let story_snapshot = props.story.clone();
        let summary_refresh_requested = *summary_refresh;
        let deps = (
            props.story.paragraphs.clone(),
            props.settings.clone(),
            *regenerate,
            *summary_refresh,
        );
        use_effect_with(deps, move |(paragraphs, settings, _, _)| {
            let my = {
                let mut guard = seq.borrow_mut();
                *guard += 1;
                *guard
            };
            suggestions.set(SuggestState::Loading);
            // the summary notice is cleared when a new attempt starts, not
            // here: this effect also reruns when an attempt ends, and
            // clearing here would erase the failure message it just set

            let suggestions = suggestions.clone();
            let summary_notice = summary_notice.clone();
            let summary_refresh = summary_refresh.clone();
            let seq = seq.clone();
            let on_summary = on_summary.clone();
            let story_snapshot = story_snapshot.clone();
            let info = story_snapshot.info.clone();
            let summary = story_snapshot.summary.clone();
            let paragraphs = paragraphs.clone();
            let settings = settings.clone();
            let seq_cleanup = seq.clone();
            let handle = Timeout::new(SUGGEST_DEBOUNCE_MS, move || {
                let num = clamp_suggestions(settings.num_suggestions);

                // Rolling summary: lazy first, then every 4th paragraph, and
                // only when an AI provider is actually configured.
                if !settings.api_key.trim().is_empty()
                    && (summary_refresh_requested
                        || summary::summary_due(
                            &story_snapshot.summary,
                            story_snapshot.summary_at,
                            &paragraphs,
                            prompt::CONTEXT_CHAR_LIMIT,
                        ))
                {
                    summary_notice.set(None);
                    let summary_seq = seq.clone();
                    let summary_notice = summary_notice.clone();
                    let summary_story = story_snapshot.clone();
                    let summary_update = on_summary.clone();
                    let summary_settings = settings.clone();
                    let summary_paragraphs = paragraphs.clone();
                    let summary_refresh = summary_refresh.clone();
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
                                summary_update.emit((
                                    summary_story.id.clone(),
                                    summary::clamp_summary(&text),
                                    summary_paragraphs.len(),
                                ));
                                summary_refresh.set(false);
                                summary_notice.set(None);
                            }
                            Err(_) => {
                                if *summary_seq.borrow() != my {
                                    return;
                                }
                                // keep the old summary text, but pace retries by paragraphs
                                summary_update.emit((
                                    summary_story.id.clone(),
                                    summary_story.summary.clone(),
                                    summary_paragraphs.len(),
                                ));
                                summary_refresh.set(false);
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

                    let user =
                        prompt::build_user_prompt(&info, &summary, &paragraphs, num, &settings);

                    // Streaming state is accumulated here and mirrored into
                    // Yew state after every delta.
                    let stream_raw = std::rc::Rc::new(std::cell::RefCell::new(
                        prompt::SuggestionStream::default(),
                    ));
                    let reasoning = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
                    let on_delta = {
                        let suggestions = suggestions.clone();
                        let stream_raw = stream_raw.clone();
                        let reasoning = reasoning.clone();
                        let seq = seq.clone();
                        move |delta: StreamDelta| {
                            if *seq.borrow() != my {
                                return;
                            }
                            let mut reasoning = reasoning.borrow_mut();
                            push_reasoning(&mut reasoning, &delta.reasoning);
                            if delta.content.is_empty() {
                                // Reasoning can arrive after content; keep
                                // whatever was already streamed on screen.
                                let (items, partial) = stream_raw.borrow().snapshot();
                                suggestions.set(SuggestState::Streaming {
                                    items,
                                    partial,
                                    reasoning: (*reasoning).clone(),
                                });
                                return;
                            }
                            let mut stream = stream_raw.borrow_mut();
                            stream.push(&delta.content);
                            let (items, partial) = stream.snapshot();
                            suggestions.set(SuggestState::Streaming {
                                items,
                                partial,
                                reasoning: (*reasoning).clone(),
                            });
                        }
                    };

                    match ai::chat_stream(&settings, prompt::build_system_prompt(), &user, on_delta)
                        .await
                    {
                        Ok(text) => {
                            if is_stale() {
                                return;
                            }
                            let streamed = stream_raw.borrow().snapshot();
                            let items = prompt::extract_suggestions(&text)
                                .or_else(|| (!streamed.0.is_empty()).then_some(streamed.0.clone()))
                                .unwrap_or_default();
                            if items.is_empty() {
                                suggestions.set(SuggestState::Failed {
                                    error: "The AI reply could not be parsed into suggestions."
                                        .to_string(),
                                    items: offline(),
                                });
                            } else {
                                suggestions.set(SuggestState::Ready {
                                    offline: false,
                                    items: items.into_iter().take(num).collect(),
                                });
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
                // a view unmount or dependency change must also invalidate
                // requests already in flight, not only future ones
                *seq_cleanup.borrow_mut() += 1;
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

    // a reload mid-edit restores the edit instead of duplicating the paragraph
    let saved_edit = use_state(|| store::load_edit_state(&props.story.id));
    let saved_before = (*saved_edit)
        .as_ref()
        .map(|state| state.before.clone())
        .unwrap_or_default();
    let saved_index = (*saved_edit)
        .as_ref()
        .filter(|state| state.index < props.story.paragraphs.len())
        .map(|state| state.index);
    let editing_index = use_state(|| saved_index);
    let draft_before_edit = use_state(|| saved_before);
    let drafts_open = use_state(|| false);
    let composer_ref = use_node_ref();

    let submit_composer = {
        let append = append_paragraph.clone();
        let draft_failed = draft_failed.clone();
        let snapshot = props.story.clone();
        let suggestions = suggestions.clone();
        let on_update = props.on_update.clone();
        let story_id = props.story.id.clone();
        let draft = draft.clone();
        let editing_index = editing_index.clone();
        let draft_before_edit = draft_before_edit.clone();
        let summary_refresh = summary_refresh.clone();
        move |text: String| {
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                return;
            }

            let Some(index) = *editing_index else {
                append(trimmed);
                return;
            };

            let mut story = snapshot.clone();
            let mut replaced = false;
            if let Some(paragraph) = story.paragraphs.get_mut(index) {
                *paragraph = trimmed;
                story.touch(now_ms());
                replaced = true;
            }
            if replaced {
                suggestions.set(SuggestState::Loading);
                summary_refresh.set(true);
                on_update.emit(story);
            }

            let restored_draft = (*draft_before_edit).clone();
            draft_failed.set(store::save_draft(&story_id, &restored_draft).is_err());
            draft.set(restored_draft);
            let _ = store::clear_edit_state(&story_id);
            editing_index.set(None);
        }
    };

    let on_add = {
        let submit = submit_composer.clone();
        let draft = draft.clone();
        Callback::from(move |_| submit((*draft).clone()))
    };

    let on_keydown = {
        let submit = submit_composer.clone();
        let draft = draft.clone();
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" && (e.ctrl_key() || e.meta_key()) {
                e.prevent_default();
                submit((*draft).clone());
            }
        })
    };

    let on_edit = {
        let draft = draft.clone();
        let draft_failed = draft_failed.clone();
        let story_id = props.story.id.clone();
        let editing_index = editing_index.clone();
        let draft_before_edit = draft_before_edit.clone();
        let composer_ref = composer_ref.clone();
        Callback::from(move |(index, paragraph): (usize, String)| {
            if let Some(current) = *editing_index
                && current != index
                && !confirm_dialog(&format!(
                    "Discard your changes to paragraph {} and edit paragraph {} instead?",
                    current + 1,
                    index + 1
                ))
            {
                return;
            }
            let before = if (*editing_index).is_none() {
                let current_draft = (*draft).clone();
                draft_before_edit.set(current_draft.clone());
                current_draft
            } else {
                (*draft_before_edit).clone()
            };
            let _ = store::save_edit_state(&story_id, &store::EditState { index, before });
            editing_index.set(Some(index));
            draft.set(paragraph.clone());
            draft_failed.set(store::save_draft(&story_id, &paragraph).is_err());
            if let Some(area) = composer_ref.cast::<HtmlTextAreaElement>() {
                let _ = area.focus();
                area.scroll_into_view();
            }
        })
    };

    let on_cancel_edit = {
        let draft = draft.clone();
        let draft_failed = draft_failed.clone();
        let story_id = props.story.id.clone();
        let editing_index = editing_index.clone();
        let draft_before_edit = draft_before_edit.clone();
        Callback::from(move |_| {
            let restored_draft = (*draft_before_edit).clone();
            draft_failed.set(store::save_draft(&story_id, &restored_draft).is_err());
            draft.set(restored_draft);
            let _ = store::clear_edit_state(&story_id);
            editing_index.set(None);
        })
    };

    let on_save_draft = {
        let draft = draft.clone();
        let draft_failed = draft_failed.clone();
        let editing_index = editing_index.clone();
        let snapshot = props.story.clone();
        let on_update = props.on_update.clone();
        let story_id = props.story.id.clone();
        Callback::from(move |_| {
            // while editing a paragraph the composer holds that paragraph, not
            // a new snippet: stashing it as a draft would lose the edit context
            if (*editing_index).is_some() {
                return;
            }
            let saved_draft = (*draft).clone();
            if saved_draft.trim().is_empty() {
                return;
            }
            let mut story = snapshot.clone();
            story.drafts.push(saved_draft);
            story.touch(now_ms());
            on_update.emit(story);
            draft_failed.set(store::save_draft(&story_id, "").is_err());
            draft.set(String::new());
        })
    };

    let on_insert_draft = {
        let draft = draft.clone();
        let draft_failed = draft_failed.clone();
        let story_id = props.story.id.clone();
        let composer_ref = composer_ref.clone();
        Callback::from(move |saved_draft: String| {
            if !draft.trim().is_empty() && !confirm_replace_draft() {
                return;
            }
            draft_failed.set(store::save_draft(&story_id, &saved_draft).is_err());
            draft.set(saved_draft);
            if let Some(area) = composer_ref.cast::<HtmlTextAreaElement>() {
                let _ = area.focus();
            }
        })
    };

    let on_toggle_drafts = {
        let drafts_open = drafts_open.clone();
        Callback::from(move |_| drafts_open.set(!*drafts_open))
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

    let on_accept = {
        let append = append_paragraph.clone();
        let editing_index = editing_index.clone();
        Callback::from(move |text: String| {
            if (*editing_index).is_none() {
                append(text);
            }
        })
    };

    let title = if props.story.info.title.trim().is_empty() {
        "Untitled story".to_string()
    } else {
        props.story.info.title.clone()
    };
    let now = now_ms();

    // The composer follows the draft's own script; before the first word it
    // follows the last paragraph, since that is what it continues.
    let composer_dir = {
        let draft_text = draft.trim();
        if draft_text.is_empty() {
            props
                .story
                .paragraphs
                .last()
                .map(|p| text_direction(p))
                .unwrap_or("ltr")
        } else {
            text_direction(draft_text)
        }
    };

    html! {
        <div class="view writer">
            <div class="writer-ambience" aria-hidden="true">
                <span class="mote mote-1"></span>
                <span class="mote mote-2"></span>
                <span class="mote mote-3"></span>
                <span class="mote mote-4"></span>
            </div>

            <header class="topbar writer-topbar">
                <button class="btn ghost back-btn" onclick={props.on_back.clone()}>
                    <span aria-hidden="true">{ "←" }</span>
                    { "Library" }
                </button>
                <div class="writer-title-block">
                    <p class="eyebrow">{ "Your story" }</p>
                    <h1 class="brand" dir={text_direction(&title)}>{ title.clone() }</h1>
                </div>
                <WriterTools
                    appearance={props.appearance.clone()}
                    settings={props.settings.clone()}
                    on_appearance={props.on_appearance.clone()}
                    on_settings={props.on_settings.clone()}
                />
            </header>

            <div class="writer-meta">
                if !props.story.info.genre.trim().is_empty() {
                    <span class="chip static" dir={text_direction(&props.story.info.genre)}>{ props.story.info.genre.clone() }</span>
                }
                if !props.story.info.tone.trim().is_empty() {
                    <span class="chip static" dir={text_direction(&props.story.info.tone)}>{ props.story.info.tone.clone() }</span>
                }
                <span>{ format!("{} words", props.story.word_count()) }</span>
                <span>{ format_updated(now, props.story.updated_at) }</span>
            </div>

            <div class="writer-layout">
                <div class="writer-main">
                    if !props.story.info.premise.trim().is_empty() {
                        <p class="writer-premise" dir={text_direction(&props.story.info.premise)}>
                            <span class="premise-text">{ props.story.info.premise.clone() }</span>
                        </p>
                    }

                    if let Some(notice) = (*summary_notice).clone() {
                        <p class="hint summary-notice" role="status">{ notice }</p>
                    }

                    if *draft_failed {
                        <p class="hint summary-notice" role="alert">
                            { "Your in-progress draft could not be saved in this browser; keep this page open or copy your text." }
                        </p>
                    }

                    <section class="reading" aria-label="Story so far">
                        if props.story.paragraphs.is_empty() {
                            <div class="reading-empty">
                                <p class="empty-title">{ "Nothing written yet." }</p>
                                <p>{ "Start with a small moment. The story only has to begin once." }</p>
                            </div>
                        } else {
                            { for props.story.paragraphs.iter().enumerate().map(|(i, paragraph)| {
                                let paragraph_text = paragraph.clone();
                                let on_edit_paragraph = on_edit.clone();
                                let editing = *editing_index == Some(i);
                                html! {
                                    <p
                                        class={classes!("paragraph", editing.then_some("editing"))}
                                        dir={text_direction(paragraph)}
                                    >
                                        { paragraph.clone() }
                                        <button
                                            type="button"
                                            class="paragraph-edit"
                                            aria-label={format!("Edit paragraph {}", i + 1)}
                                            title="Edit this paragraph"
                                            onclick={Callback::from(move |e: MouseEvent| {
                                                e.stop_propagation();
                                                on_edit_paragraph.emit((i, paragraph_text.clone()));
                                            })}
                                        >
                                            <span aria-hidden="true">{ "✎" }</span>
                                            <span class="paragraph-edit-label">{ "Edit" }</span>
                                        </button>
                                    </p>
                                }
                            }) }
                        }
                    </section>

                    if let SuggestState::Streaming { reasoning, .. } = &*suggestions {
                        if !reasoning.is_empty() {
                            <ReasoningPanel reasoning={reasoning.clone()} />
                        }
                    }

                    <section class={classes!("composer", (*editing_index).is_some().then_some("editing"))}>
                        <div class="composer-head">
                            <label for="composer-box">
                                { if (*editing_index).is_some() { "Edit paragraph" } else { "Write the next paragraph" } }
                            </label>
                            <span class="word-hint">{ format!("{} words", draft.split_whitespace().count()) }</span>
                        </div>
                        <textarea
                            id="composer-box"
                            ref={composer_ref}
                            rows={6}
                            placeholder={if (*editing_index).is_some() { "Edit this paragraph…" } else { "Continue the story…" }}
                            dir={composer_dir}
                            value={(*draft).clone()}
                            oninput={on_draft}
                            onkeydown={on_keydown}
                        />
                        <div class="composer-footer">
                            <div class="composer-secondary">
                                <button
                                    type="button"
                                    class="btn ghost small draft-button"
                                    title="Save current text as a draft and clear the input"
                                    onclick={on_save_draft}
                                    disabled={draft.trim().is_empty() || (*editing_index).is_some()}
                                >
                                    { "Draft" }
                                </button>
                                <button
                                    type="button"
                                    class="btn ghost small drafts-toggle"
                                    title="Show drafts saved for this story"
                                    onclick={on_toggle_drafts}
                                    aria-expanded={if *drafts_open { "true" } else { "false" }}
                                    aria-controls="drafts-panel"
                                >
                                    { format!("Drafts ({})", props.story.drafts.len()) }
                                </button>
                                if (*editing_index).is_some() {
                                    <button
                                        type="button"
                                        class="btn ghost small cancel-edit"
                                        onclick={on_cancel_edit}
                                    >
                                        { "Cancel edit" }
                                    </button>
                                }
                            </div>
                            <button
                                class="btn primary"
                                onclick={on_add}
                                disabled={draft.trim().is_empty()}
                            >
                                { if (*editing_index).is_some() { "Update paragraph" } else { "Add paragraph" } }
                                <span aria-hidden="true">{ if (*editing_index).is_some() { "✓" } else { "→" } }</span>
                            </button>
                        </div>
                        <p class="hint shortcut-hint">
                            { if (*editing_index).is_some() {
                                "Ctrl/⌘ + Enter to update · Cancel edit restores what you were writing"
                            } else {
                                "Ctrl/⌘ + Enter to add · Draft saves for later · in-progress text saves automatically"
                            } }
                        </p>

                        if *drafts_open {
                            <section class="drafts-panel" id="drafts-panel" aria-label="Saved drafts">
                                <div class="drafts-head">
                                    <h3>{ "Drafts for this story" }</h3>
                                    <span>{ format!("{} saved", props.story.drafts.len()) }</span>
                                </div>
                                if props.story.drafts.is_empty() {
                                    <p class="hint">{ "No saved drafts. Write something, then choose Draft." }</p>
                                } else {
                                    <ul class="drafts-list">
                                        { for props.story.drafts.iter().enumerate().map(|(i, saved_draft)| {
                                            let saved_draft = saved_draft.clone();
                                            let value = saved_draft.clone();
                                            let on_insert_draft = on_insert_draft.clone();
                                            html! {
                                                <li key={i}>
                                                    <button
                                                        type="button"
                                                        class="draft-item"
                                                        dir={text_direction(&saved_draft)}
                                                        title="Insert this draft into the input"
                                                        onclick={Callback::from(move |_| on_insert_draft.emit(value.clone()))}
                                                    >
                                                        { saved_draft }
                                                    </button>
                                                </li>
                                            }
                                        }) }
                                    </ul>
                                }
                            </section>
                        }
                    </section>
                </div>

                <aside class="writer-rail" aria-label="Suggestions">
                    { match &*suggestions {
                        SuggestState::Loading => html! {
                            <WaitingPanel count={clamp_suggestions(props.settings.num_suggestions)} />
                        },
                        SuggestState::Streaming { items, partial, .. } => html! {
                            <StreamingList
                                items={items.clone()}
                                partial={partial.clone()}
                                count={clamp_suggestions(props.settings.num_suggestions)}
                            />
                        },
                        SuggestState::Ready { offline, items } => html! {
                            <SuggestList
                                items={items.clone()}
                                offline={*offline}
                                accept_disabled={(*editing_index).is_some()}
                                error={None::<String>}
                                copied_idx={*copied_idx}
                                copy_failed_idx={*copy_failed_idx}
                                on_accept={on_accept.clone()}
                                on_copy={on_copy.clone()}
                                on_regenerate={on_regenerate.clone()}
                            />
                        },
                        SuggestState::Failed { error, items } => html! {
                            <SuggestList
                                items={items.clone()}
                                offline={true}
                                accept_disabled={(*editing_index).is_some()}
                                error={Some(error.clone())}
                                copied_idx={*copied_idx}
                                copy_failed_idx={*copy_failed_idx}
                                on_accept={on_accept.clone()}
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
struct WriterToolsProps {
    appearance: Appearance,
    settings: Settings,
    on_appearance: Callback<Appearance>,
    on_settings: Callback<Settings>,
}

/// The "Aa" panel: reading preferences and suggestion options are editable
/// without leaving the page being written.
#[function_component(WriterTools)]
fn writer_tools(props: &WriterToolsProps) -> Html {
    // Everything the callbacks touch is cloned first: props are borrowed and
    // Callback requires 'static closures.
    let current_appearance = props.appearance.clone();
    let current_settings = props.settings.clone();
    let appearance = move |field: &'static str, value: String| {
        let mut next = current_appearance.clone();
        match field {
            "font_size" => next.font_size = value,
            "font_family" => next.font_family = value,
            "line_height" => next.line_height = value,
            _ => next.reading_width = value,
        }
        next
    };
    let set_appearance = {
        let on = props.on_appearance.clone();
        let appearance = appearance.clone();
        move |field: &'static str, value: String| {
            let next = appearance(field, value);
            on.emit(next);
        }
    };
    let settings = move |change: &dyn Fn(&mut Settings)| {
        let mut next = current_settings.clone();
        change(&mut next);
        next
    };
    let set_settings = {
        let on = props.on_settings.clone();
        let settings = settings.clone();
        move |change: &dyn Fn(&mut Settings)| on.emit(settings(change))
    };

    let font_size = {
        let set = set_appearance.clone();
        Callback::from(move |value: String| set("font_size", value))
    };
    let font_family = {
        let set = set_appearance.clone();
        Callback::from(move |value: String| set("font_family", value))
    };
    let line_height = {
        let set = set_appearance.clone();
        Callback::from(move |value: String| set("line_height", value))
    };
    let reading_width = {
        let set = set_appearance.clone();
        Callback::from(move |value: String| set("reading_width", value))
    };

    let on_count = {
        let set = set_settings.clone();
        Callback::from(move |e: InputEvent| {
            let input: web_sys::HtmlInputElement = e.target_unchecked_into();
            if let Ok(value) = input.value().trim().parse::<usize>() {
                set(&move |s: &mut Settings| s.num_suggestions = value);
            }
        })
    };
    let on_min = {
        let set = set_settings.clone();
        Callback::from(move |e: InputEvent| {
            let input: web_sys::HtmlInputElement = e.target_unchecked_into();
            if let Ok(value) = input.value().trim().parse::<u32>() {
                set(&move |s: &mut Settings| s.min_words = value);
            }
        })
    };
    let on_max = {
        let set = set_settings.clone();
        Callback::from(move |e: InputEvent| {
            let input: web_sys::HtmlInputElement = e.target_unchecked_into();
            if let Ok(value) = input.value().trim().parse::<u32>() {
                set(&move |s: &mut Settings| s.max_words = value);
            }
        })
    };
    let on_style = {
        let set = set_settings.clone();
        Callback::from(move |e: Event| {
            let select: web_sys::HtmlSelectElement = e.target_unchecked_into();
            let value = select.value();
            set(&move |s: &mut Settings| s.style = value.clone());
        })
    };

    html! {
        <details class="writer-tools">
            <summary class="btn ghost" aria-label="Aa Options — display and writing options">
                <span class="tools-glyph" aria-hidden="true">{ "Aa" }</span>
                <span>{ "Options" }</span>
            </summary>
            <div class="writer-tools-panel">
                <section class="tools-group">
                    <h4>{ "Reading" }</h4>
                    <Segmented
                        label="Text size"
                        options={vec![("sm", "S"), ("md", "M"), ("lg", "L"), ("xl", "XL")]}
                        value={props.appearance.font_size.clone()}
                        on_select={font_size}
                    />
                    <Segmented
                        label="Typeface"
                        options={vec![("serif", "Serif"), ("sans", "Sans")]}
                        value={props.appearance.font_family.clone()}
                        on_select={font_family}
                    />
                    <Segmented
                        label="Line spacing"
                        options={vec![("compact", "Compact"), ("normal", "Normal"), ("airy", "Airy")]}
                        value={props.appearance.line_height.clone()}
                        on_select={line_height}
                    />
                    <Segmented
                        label="Page width"
                        options={vec![("narrow", "Narrow"), ("normal", "Normal"), ("wide", "Wide")]}
                        value={props.appearance.reading_width.clone()}
                        on_select={reading_width}
                    />
                </section>

                <section class="tools-group">
                    <h4>{ "Suggestions" }</h4>
                    <label class="tools-field" for="tools-count">
                        <span>{ "How many" }</span>
                        <input
                            id="tools-count"
                            type="number"
                            min={MIN_SUGGESTIONS.to_string()}
                            max={MAX_SUGGESTIONS.to_string()}
                            value={props.settings.num_suggestions.to_string()}
                            oninput={on_count}
                        />
                    </label>
                    <div class="tools-row">
                        <label class="tools-field" for="tools-min">
                            <span>{ "Shortest" }</span>
                            <input
                                id="tools-min"
                                type="number"
                                min={MIN_WORDS_FLOOR.to_string()}
                                max={MIN_WORDS_CEIL.to_string()}
                                step={WORD_STEP.to_string()}
                                value={props.settings.min_words.to_string()}
                                oninput={on_min}
                            />
                        </label>
                        <label class="tools-field" for="tools-max">
                            <span>{ "Longest" }</span>
                            <input
                                id="tools-max"
                                type="number"
                                min={(MIN_WORDS_FLOOR + MIN_WORD_RANGE_GAP).to_string()}
                                max={MAX_WORDS_CEIL.to_string()}
                                step={WORD_STEP.to_string()}
                                value={props.settings.max_words.to_string()}
                                oninput={on_max}
                            />
                        </label>
                    </div>
                    <label class="tools-field" for="tools-style">
                        <span>{ "Voice" }</span>
                        <select id="tools-style" value={props.settings.style.clone()} onchange={on_style}>
                            { for STYLES.iter().map(|(id, label)| html! {
                                <option value={*id} selected={props.settings.style == *id}>{ *label }</option>
                            }) }
                        </select>
                    </label>
                    <p class="hint">{ format!("Words per suggestion · voice: {}", style_label(&props.settings.style)) }</p>
                </section>
            </div>
        </details>
    }
}

const WAITING_PHRASES: [&str; 6] = [
    "Reading the room…",
    "Listening to your characters…",
    "Weighing what comes next…",
    "Following the thread…",
    "Checking continuity…",
    "Sharpening a sentence…",
];

#[derive(Properties, PartialEq)]
struct WaitingProps {
    count: usize,
}

/// The pre-answer state: rotating phrases and a live clock so a slow provider
/// never looks frozen.
#[function_component(WaitingPanel)]
fn waiting_panel(props: &WaitingProps) -> Html {
    let seconds = use_state(|| 0u32);
    // under reduced motion the rotating phrases and ticking clock are churn,
    // not signalling: freeze on one static phrase (CSS kills the motion too)
    let reduced_motion = use_state(|| {
        web_sys::window()
            .and_then(|window| window.match_media("(prefers-reduced-motion: reduce)").ok())
            .flatten()
            .map(|query| query.matches())
            .unwrap_or(false)
    });
    {
        let seconds = seconds.clone();
        let reduced_motion = *reduced_motion;
        use_effect_with((), move |_| {
            if reduced_motion {
                return Box::new(|| {}) as Box<dyn FnOnce()>;
            }
            let interval = Interval::new(1_000, move || seconds.set(*seconds + 1));
            Box::new(move || drop(interval)) as Box<dyn FnOnce()>
        });
    }
    let phrase = if *reduced_motion {
        "Generating suggestions…"
    } else {
        WAITING_PHRASES[(*seconds as usize / 3) % WAITING_PHRASES.len()]
    };

    html! {
        <section class="suggestions waiting">
            <div class="suggest-head">
                <h3>{ "Suggestions" }</h3>
                <span class="thinking" aria-hidden="true"></span>
                if !*reduced_motion {
                    <span class="waiting-time" aria-hidden="true">{ format!("{}s", *seconds) }</span>
                }
            </div>
            <div class="waiting-status">
                <span class="waiting-dots" aria-hidden="true"><i></i><i></i><i></i></span>
                <span class="waiting-phrase" aria-hidden="true">{ phrase }</span>
                <span class="sr-only" role="status">{ "Generating suggestions…" }</span>
            </div>
            <div class="waiting-progress" aria-hidden="true"><span></span></div>
            <div class="suggest-grid">
                { for (0..props.count).map(|_| html! { <div class="skeleton card-skeleton" /> }) }
            </div>
        </section>
    }
}

#[derive(Properties, PartialEq)]
struct ReasoningPanelProps {
    reasoning: String,
}

#[function_component(ReasoningPanel)]
fn reasoning_panel(props: &ReasoningPanelProps) -> Html {
    let body_ref = use_node_ref();
    {
        let body_ref = body_ref.clone();
        let reasoning = props.reasoning.clone();
        use_effect_with(reasoning, move |_| {
            if let Some(body) = body_ref.cast::<web_sys::Element>() {
                // follow the stream only when the reader is already at the
                // bottom; reading earlier reasoning must not be yanked away
                let near_bottom = (body.scroll_top() + body.client_height()) as f64
                    >= (body.scroll_height() - 48) as f64;
                if near_bottom {
                    body.set_scroll_top(body.scroll_height());
                }
            }
            move || {}
        });
    }

    html! {
        <details class="reasoning reasoning-dock" open=true>
            <summary>
                <span class="reasoning-dot" aria-hidden="true"></span>
                { "AI thinking" }
                <span class="reasoning-live">{ "streaming" }</span>
            </summary>
            <div class="reasoning-text" ref={body_ref}>{ props.reasoning.clone() }</div>
        </details>
    }
}

#[derive(Properties, PartialEq)]
struct StreamingProps {
    items: Vec<String>,
    partial: Option<String>,
    count: usize,
}

#[function_component(StreamingList)]
fn streaming_list(props: &StreamingProps) -> Html {
    let nothing_yet = props.items.is_empty() && props.partial.is_none();
    html! {
        <section class="suggestions streaming">
            <div class="suggest-head">
                <h3>{ "Suggestions" }</h3>
                <span class="badge">{ "AI" }</span>
                <span class="streaming-live" aria-hidden="true"></span>
            </div>

            if nothing_yet {
                <div class="waiting-status">
                    <span class="waiting-dots" aria-hidden="true"><i></i><i></i><i></i></span>
                    <span class="waiting-phrase">{ "The first words are on their way…" }</span>
                </div>
                <div class="suggest-grid">
                    { for (0..props.count).map(|_| html! { <div class="skeleton card-skeleton" /> }) }
                </div>
            } else {
                <div class="suggest-grid">
                    { for props.items.iter().enumerate().map(|(i, text)| html! {
                        <article class="suggest-card streamed">
                            <div class="suggest-card-head">
                                <span class="suggest-number" aria-hidden="true">{ format!("{:02}", i + 1) }</span>
                                <span class="suggest-kicker">{ "Continuation" }</span>
                            </div>
                            <p class="suggest-text" dir={text_direction(text)}>{ text.clone() }</p>
                        </article>
                    }) }
                    if let Some(partial) = &props.partial {
                        <article class="suggest-card streaming">
                            <div class="suggest-card-head">
                                <span class="suggest-number" aria-hidden="true">
                                    { format!("{:02}", props.items.len() + 1) }
                                </span>
                                <span class="suggest-kicker">{ "Writing…" }</span>
                                <span class="caret" aria-hidden="true"></span>
                            </div>
                            <p class="suggest-text" dir={text_direction(partial)}>{ partial.clone() }</p>
                        </article>
                    }
                </div>
            }
        </section>
    }
}

#[derive(Properties, PartialEq)]
pub(crate) struct SuggestListProps {
    pub(crate) items: Vec<String>,
    pub(crate) offline: bool,
    /// A paragraph is being edited in place; accepting would append instead
    /// of updating, so the button stays disabled with an explanation.
    pub(crate) accept_disabled: bool,
    pub(crate) error: Option<String>,
    pub(crate) copied_idx: Option<usize>,
    pub(crate) copy_failed_idx: Option<usize>,
    pub(crate) on_accept: Callback<String>,
    pub(crate) on_copy: Callback<(usize, String)>,
    pub(crate) on_regenerate: Callback<MouseEvent>,
}

#[function_component(SuggestList)]
pub(crate) fn suggest_list(props: &SuggestListProps) -> Html {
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
                                <p class="suggest-text" dir={text_direction(text)}>{ text.clone() }</p>
                                <div class="suggest-actions">
                                    <button
                                        class="btn primary"
                                        disabled={props.accept_disabled}
                                        title={if props.accept_disabled { "Finish editing the paragraph first" } else { "Append this continuation to the story" }}
                                        onclick={Callback::from(move |_| accept.emit(text_for_accept.clone()))}
                                    >
                                        { "Use this" }
                                    </button>
                                    <button
                                        class="btn ghost"
                                        onclick={Callback::from(move |_| copy.emit((i, text_for_copy.clone())))}
                                    >
                                        { if copied { "Copied!" } else if copy_failed { "Copy failed" } else { "Copy" } }
                                    </button>
                                    <span class="sr-only" role="status">
                                        { if copied {
                                            format!("Suggestion {} copied", i + 1)
                                        } else if copy_failed {
                                            format!("Copying suggestion {} failed", i + 1)
                                        } else {
                                            String::new()
                                        } }
                                    </span>
                                </div>
                            </article>
                        }
                    })}
                </div>
            }
        </section>
    }
}
