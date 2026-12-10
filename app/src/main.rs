// Host builds exist only for checks and IDE support; the real binary is wasm.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod ai;
mod domain;
mod export;
mod prompt;
mod store;
mod suggestion_engine;
mod summary;
mod views;

use domain::{Appearance, Settings, Story, StoryInfo, now_ms};
use std::cmp::Ordering;
use views::{library::Library, settings::SettingsView, setup::Setup, writer::Writer};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use yew::prelude::*;

const AUTOSAVE_DEBOUNCE_MS: u32 = 800;

#[derive(Clone, Copy, PartialEq, Eq)]
enum AutosaveState {
    Saved,
    Saving,
    Failed,
}

enum View {
    Library,
    Setup,
    Writer(String),
    Settings,
}

#[function_component(App)]
fn app() -> Html {
    let stories = use_state(store::load_stories);
    let settings = use_state(store::load_settings);
    let view = use_state(|| View::Library);
    let autosave = use_state(|| AutosaveState::Saved);
    let settings_error = use_state(|| None::<String>);
    let theme = use_state(store::load_theme);
    let appearance = use_state(store::load_appearance);

    // Debounced autosave: the last write wins, and unmount cancels the timer.
    let autosave_initialized = use_mut_ref(|| false);
    let save_pending = use_mut_ref(|| false);
    {
        let stories = stories.clone();
        let autosave = autosave.clone();
        let autosave_initialized = autosave_initialized.clone();
        let save_pending = save_pending.clone();
        use_effect_with((*stories).clone(), move |stories| {
            if !*autosave_initialized.borrow() {
                *autosave_initialized.borrow_mut() = true;
                return Box::new(move || {}) as Box<dyn FnOnce()>;
            }

            let snapshot = stories.clone();
            *save_pending.borrow_mut() = true;
            autosave.set(AutosaveState::Saving);
            let autosave = autosave.clone();
            let save_pending = save_pending.clone();
            let handle = gloo_timers::callback::Timeout::new(AUTOSAVE_DEBOUNCE_MS, move || {
                let result = store::save_stories(&snapshot);
                let succeeded = result.is_ok();
                *save_pending.borrow_mut() = !succeeded;
                autosave.set(if succeeded {
                    AutosaveState::Saved
                } else {
                    AutosaveState::Failed
                });
            });
            Box::new(move || {
                handle.cancel();
            }) as Box<dyn FnOnce()>
        });
    }

    // the debounce must not cost the last write when the tab goes away
    {
        // cloned handles keep old snapshots; rebind pagehide as stories change
        let autosave = autosave.clone();
        let save_pending = save_pending.clone();
        use_effect_with((*stories).clone(), move |stories| {
            let snapshot = stories.clone();
            let flush = Closure::<dyn FnMut()>::new(move || {
                if !*save_pending.borrow() {
                    return;
                }
                let result = store::save_stories(&snapshot);
                let succeeded = result.is_ok();
                *save_pending.borrow_mut() = !succeeded;
                autosave.set(if succeeded {
                    AutosaveState::Saved
                } else {
                    AutosaveState::Failed
                });
            });
            if let Some(window) = web_sys::window() {
                window.set_onpagehide(Some(flush.as_ref().unchecked_ref()));
            }
            move || {
                if let Some(window) = web_sys::window() {
                    window.set_onpagehide(None);
                }
                drop(flush);
            }
        });
    }

    {
        let theme = theme.clone();
        use_effect_with((*theme).clone(), move |theme| {
            if let Some(document) = web_sys::window().and_then(|window| window.document())
                && let Some(root) = document.document_element()
            {
                let _ = root.set_attribute("data-theme", theme);
            }
            if let Err(message) = store::save_theme(theme) {
                web_sys::console::warn_1(&message.into());
            }
            move || {}
        });
    }

    // Reading preferences are attributes on <html>; the stylesheet reacts to
    // them, so they apply instantly to every view, including mid-writing.
    {
        let appearance = appearance.clone();
        use_effect_with((*appearance).clone(), move |appearance| {
            if let Some(document) = web_sys::window().and_then(|window| window.document())
                && let Some(root) = document.document_element()
            {
                let _ = root.set_attribute("data-font-size", &appearance.font_size);
                let _ = root.set_attribute("data-font-family", &appearance.font_family);
                let _ = root.set_attribute("data-line-height", &appearance.line_height);
                let _ = root.set_attribute("data-reading-width", &appearance.reading_width);
            }
            if let Err(message) = store::save_appearance(appearance) {
                web_sys::console::warn_1(&message.into());
            }
            move || {}
        });
    }

    let on_new = {
        let view = view.clone();
        Callback::from(move |_: MouseEvent| view.set(View::Setup))
    };

    let on_cancel_setup = {
        let view = view.clone();
        Callback::from(move |_: MouseEvent| view.set(View::Library))
    };

    let on_open = {
        let view = view.clone();
        Callback::from(move |id: String| view.set(View::Writer(id)))
    };

    let on_delete = {
        let stories = stories.clone();
        let view = view.clone();
        let autosave = autosave.clone();
        Callback::from(move |id: String| {
            let remaining: Vec<Story> = (*stories).iter().filter(|s| s.id != id).cloned().collect();
            stories.set(remaining);
            // an orphaned draft would outlive its story
            if store::save_draft(&id, "").is_err() {
                autosave.set(AutosaveState::Failed);
            }
            if matches!(&*view, View::Writer(open) if *open == id) {
                view.set(View::Library);
            }
        })
    };

    let on_create = {
        let stories = stories.clone();
        let view = view.clone();
        Callback::from(move |info: StoryInfo| {
            let story = Story::new(info, now_ms());
            let mut next = (*stories).clone();
            next.push(story.clone());
            stories.set(next);
            view.set(View::Writer(story.id));
        })
    };

    let on_update = {
        let stories = stories.clone();
        Callback::from(move |updated: Story| {
            let mut next = (*stories).clone();
            if let Some(existing) = next.iter_mut().find(|s| s.id == updated.id) {
                *existing = updated;
            }
            stories.set(next);
        })
    };

    let mut sorted = (*stories).clone();
    sorted.sort_by(|a, b| {
        b.updated_at
            .partial_cmp(&a.updated_at)
            .unwrap_or(Ordering::Equal)
    });

    let writer_story = match &*view {
        View::Writer(id) => sorted.iter().find(|s| &s.id == id).cloned(),
        _ => None,
    };

    let on_back = {
        let view = view.clone();
        Callback::from(move |_: MouseEvent| view.set(View::Library))
    };

    let on_open_settings = {
        let view = view.clone();
        Callback::from(move |_: MouseEvent| view.set(View::Settings))
    };

    let on_save_settings = {
        let settings = settings.clone();
        let view = view.clone();
        let settings_error = settings_error.clone();
        Callback::from(move |updated: Settings| {
            if let Err(message) = store::save_settings(&updated) {
                settings_error.set(Some(format!(
                    "Settings could not be saved in this browser: {message}"
                )));
                return;
            }
            settings_error.set(None);
            settings.set(updated);
            view.set(View::Library);
        })
    };

    let on_cancel_settings = {
        let view = view.clone();
        let settings_error = settings_error.clone();
        Callback::from(move |_: MouseEvent| {
            settings_error.set(None);
            view.set(View::Library);
        })
    };

    let on_theme = {
        let theme = theme.clone();
        Callback::from(move |value: String| theme.set(value))
    };

    let on_appearance = {
        let appearance = appearance.clone();
        Callback::from(move |updated: Appearance| appearance.set(updated.sanitized()))
    };

    // Writing options changed from inside the writer apply immediately; the
    // Settings view remains the place that reports save errors.
    let on_quick_settings = {
        let settings = settings.clone();
        Callback::from(move |updated: Settings| {
            let updated = updated.sanitized();
            if let Err(message) = store::save_settings(&updated) {
                web_sys::console::warn_1(&message.into());
            }
            settings.set(updated);
        })
    };

    let autosave_label = match *autosave {
        AutosaveState::Saved => "Saved",
        AutosaveState::Saving => "Saving…",
        AutosaveState::Failed => "Save failed",
    };
    let autosave_class = match *autosave {
        AutosaveState::Saved => "saved",
        AutosaveState::Saving => "saving",
        AutosaveState::Failed => "failed",
    };

    html! {
        <div class="app">
            { match (&*view, writer_story) {
                (View::Setup, _) => html! {
                    <Setup on_create={on_create} on_cancel={on_cancel_setup} />
                },
                (View::Settings, _) => html! {
                    <SettingsView
                        settings={(*settings).clone()}
                        appearance={(*appearance).clone()}
                        theme={(*theme).clone()}
                        on_appearance={on_appearance}
                        on_theme={on_theme}
                        on_save={on_save_settings}
                        on_cancel={on_cancel_settings}
                        error={(*settings_error).clone()}
                    />
                },
                (View::Writer(_), Some(story)) => html! {
                    <Writer
                        story={story}
                        settings={(*settings).clone()}
                        appearance={(*appearance).clone()}
                        on_appearance={on_appearance}
                        on_settings={on_quick_settings}
                        on_update={on_update}
                        on_back={on_back}
                    />
                },
                _ => html! {
                    <Library
                        stories={sorted.clone()}
                        on_open={on_open}
                        on_delete={on_delete}
                        on_new={on_new}
                        on_settings={on_open_settings}
                        theme={(*theme).clone()}
                        on_theme={on_theme}
                    />
                },
            } }
            <div
                class={classes!("autosave-indicator", autosave_class)}
                aria-live="polite"
                aria-atomic="true"
                role="status"
                title={if *autosave == AutosaveState::Failed { "Changes could not be saved in this browser." } else { "" }}
            >
                <span class="autosave-dot" aria-hidden="true"></span>
                { autosave_label }
            </div>
        </div>
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    // yew's default root is <body> and mounting clears it, which would throw
    // away the page's own markup — mount into the container instead
    let root = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("root"));
    match root {
        Some(root) => yew::Renderer::<App>::with_root(root).render(),
        None => yew::Renderer::<App>::new().render(),
    };
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!(
        "This is a WebAssembly (Yew) app. Run it with `trunk serve` (or build for wasm32-unknown-unknown)."
    );
}
