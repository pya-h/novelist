// Host builds exist only for checks and IDE support; the real binary is wasm.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod ai;
mod domain;
mod prompt;
mod store;
mod suggestion_engine;
mod summary;
mod views;

use domain::{Settings, Story, StoryInfo, now_ms};
use std::cmp::Ordering;
use views::{library::Library, settings::SettingsView, setup::Setup, writer::Writer};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use yew::prelude::*;

const AUTOSAVE_DEBOUNCE_MS: u32 = 800;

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

    // Debounced autosave: the last write wins, and unmount cancels the timer.
    {
        let stories = stories.clone();
        use_effect_with((*stories).clone(), move |stories| {
            let snapshot = stories.clone();
            let handle = gloo_timers::callback::Timeout::new(AUTOSAVE_DEBOUNCE_MS, move || {
                web_sys::console::log_1(
                    &format!("[dbg] autosave timeout len={}", snapshot.len()).into(),
                );
                store::save_stories(&snapshot);
            });
            move || {
                handle.cancel();
            }
        });
    }

    // the debounce must not cost the last write when the tab goes away
    {
        let stories = stories.clone();
        use_effect_with((), move |_| {
            let stories = stories.clone();
            let flush = Closure::<dyn FnMut()>::new(move || {
                web_sys::console::log_1(
                    &format!("[dbg] pagehide flush len={}", stories.len()).into(),
                );
                store::save_stories(&stories);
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
        Callback::from(move |id: String| {
            let remaining: Vec<Story> = (*stories).iter().filter(|s| s.id != id).cloned().collect();
            stories.set(remaining);
            // an orphaned draft would outlive its story
            store::save_draft(&id, "");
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
        Callback::from(move |updated: Settings| {
            store::save_settings(&updated);
            settings.set(updated);
            view.set(View::Library);
        })
    };

    let on_cancel_settings = {
        let view = view.clone();
        Callback::from(move |_: MouseEvent| view.set(View::Library))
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
                        on_save={on_save_settings}
                        on_cancel={on_cancel_settings}
                    />
                },
                (View::Writer(_), Some(story)) => html! {
                    <Writer
                        story={story}
                        settings={(*settings).clone()}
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
                    />
                },
            } }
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
