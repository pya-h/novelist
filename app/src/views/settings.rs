use crate::ai::{self, AiError, PRESETS};
use crate::domain::{
    Appearance, FONT_FAMILIES, FONT_SIZES, LINE_HEIGHTS, MAX_SUGGESTIONS, MAX_WORDS_CEIL,
    MIN_SUGGESTIONS, MIN_WORD_RANGE_GAP, MIN_WORDS_CEIL, MIN_WORDS_FLOOR, READING_WIDTHS, STYLES,
    Settings, WORD_STEP, format_updated, now_ms,
};
use crate::store::{self, ModelCache};
use crate::views::controls::Segmented;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub(crate) struct SettingsProps {
    pub(crate) settings: Settings,
    pub(crate) appearance: Appearance,
    pub(crate) theme: String,
    pub(crate) on_appearance: Callback<Appearance>,
    pub(crate) on_theme: Callback<String>,
    pub(crate) on_save: Callback<Settings>,
    pub(crate) on_cancel: Callback<MouseEvent>,
    pub(crate) error: Option<String>,
}

#[derive(Clone, PartialEq)]
enum TestState {
    Idle,
    Testing,
    Passed,
    Failed(AiError),
}

/// One-line verdict for the provider/model, from the only signals the browser
/// can actually observe: the last test result and whether the model id is in
/// the provider's published list.
fn status_line(state: &TestState, has_key: bool) -> (&'static str, &'static str) {
    match state {
        TestState::Idle if !has_key => (
            "warn",
            "No key yet — suggestions run on the offline engine until one is added.",
        ),
        TestState::Idle => ("idle", "Not checked yet — run a connection test."),
        TestState::Testing => ("busy", "Checking the provider and model…"),
        TestState::Passed => ("ok", "Available: the provider answered with this model."),
        TestState::Failed(error) => (
            error_tone(error),
            match error {
                AiError::NoKey => "No API key configured.",
                AiError::NoEndpoint => "No endpoint configured.",
                AiError::Timeout => "The provider did not answer in time.",
                AiError::Network => "The provider is unreachable from this browser.",
                AiError::Status {
                    code: 401 | 403, ..
                } => "The provider rejected the key (unauthorized).",
                AiError::Status { code: 404, .. } => "The model was not found at this endpoint.",
                AiError::Status { code: 429, .. } => {
                    "Rate limited — the key is valid but has no quota right now."
                }
                AiError::Status { code, .. } => match code {
                    500..=599 => "The provider had a server error.",
                    _ => "The provider refused the request.",
                },
                AiError::Parse => "The provider answered in an unexpected shape.",
                AiError::ProviderMessage(_) => "The provider reported an error mid-stream.",
            },
        ),
    }
}

fn error_tone(error: &AiError) -> &'static str {
    match error {
        AiError::Status { code: 429, .. } | AiError::Parse | AiError::ProviderMessage(_) => "warn",
        _ => "danger",
    }
}

#[function_component(SettingsView)]
pub(crate) fn settings_view(props: &SettingsProps) -> Html {
    let preset = use_state(|| props.settings.preset.clone());
    let base_url = use_state(|| props.settings.base_url.clone());
    let api_key = use_state(|| props.settings.api_key.clone());
    let model = use_state(|| props.settings.model.clone());
    let num_suggestions = use_state(|| props.settings.num_suggestions.to_string());
    let min_words = use_state(|| props.settings.min_words.to_string());
    let max_words = use_state(|| props.settings.max_words.to_string());
    let style = use_state(|| props.settings.style.clone());

    // one storage read seeds both the list and its timestamp
    let initial_cache = use_state(|| store::load_models_cache(&props.settings.base_url));
    let cached_models = (*initial_cache).clone();
    let models = use_state(move || {
        cached_models
            .as_ref()
            .map(|cache| cache.models.clone())
            .unwrap_or_default()
    });
    let models_cached_at = use_state(|| (*initial_cache).as_ref().map(|cache| cache.fetched_at));
    let models_loading = use_state(|| false);
    let models_error = use_state(|| None::<String>);
    let test_state = use_state(|| TestState::Idle);
    let models_seq = use_mut_ref(|| 0u32);
    let test_seq = use_mut_ref(|| 0u32);

    let text_input = |state: &UseStateHandle<String>| {
        let state = state.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            state.set(input.value());
        })
    };

    let reset_test = {
        let test_state = test_state.clone();
        let test_seq = test_seq.clone();
        Callback::from(move |_: ()| {
            *test_seq.borrow_mut() += 1;
            test_state.set(TestState::Idle);
        })
    };

    let reload_cached_models = {
        let models = models.clone();
        let models_cached_at = models_cached_at.clone();
        Callback::from(move |url: String| {
            let cache = store::load_models_cache(&url);
            models.set(cache.as_ref().map(|c| c.models.clone()).unwrap_or_default());
            models_cached_at.set(cache.map(|c| c.fetched_at));
        })
    };

    let on_preset = {
        let preset = preset.clone();
        let base_url = base_url.clone();
        let model = model.clone();
        let models_loading = models_loading.clone();
        let models_error = models_error.clone();
        let models_seq = models_seq.clone();
        let reset_test = reset_test.clone();
        let reload_cached_models = reload_cached_models.clone();
        Callback::from(move |e: web_sys::Event| {
            let select: HtmlSelectElement = e.target_unchecked_into();
            let value = select.value();
            let chosen = ai::preset_by_id(&value);
            preset.set(value);
            base_url.set(chosen.base_url.to_string());
            model.set(chosen.default_model.to_string());
            // results from the previous provider must not repopulate this one
            *models_seq.borrow_mut() += 1;
            models_loading.set(false);
            models_error.set(None);
            reload_cached_models.emit(chosen.base_url.to_string());
            reset_test.emit(());
        })
    };

    let on_base_url = {
        let base_url = base_url.clone();
        let models_loading = models_loading.clone();
        let models_error = models_error.clone();
        let models_seq = models_seq.clone();
        let reset_test = reset_test.clone();
        let reload_cached_models = reload_cached_models.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let value = input.value();
            base_url.set(value.clone());
            *models_seq.borrow_mut() += 1;
            models_loading.set(false);
            models_error.set(None);
            reload_cached_models.emit(value);
            reset_test.emit(());
        })
    };

    let on_api_key = {
        let api_key = api_key.clone();
        let reset_test = reset_test.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            api_key.set(input.value());
            reset_test.emit(());
        })
    };

    let on_model = {
        let model = model.clone();
        let reset_test = reset_test.clone();
        Callback::from(move |value: String| {
            model.set(value);
            reset_test.emit(());
        })
    };

    let snapshot = {
        let preset = preset.clone();
        let base_url = base_url.clone();
        let api_key = api_key.clone();
        let model = model.clone();
        let num_suggestions = num_suggestions.clone();
        let min_words = min_words.clone();
        let max_words = max_words.clone();
        let style = style.clone();
        move || {
            Settings {
                preset: (*preset).clone(),
                base_url: (*base_url).trim().to_string(),
                api_key: (*api_key).trim().to_string(),
                model: (*model).trim().to_string(),
                num_suggestions: parse_num_suggestions(&num_suggestions),
                min_words: parse_u32(&min_words, crate::domain::DEFAULT_MIN_WORDS),
                max_words: parse_u32(&max_words, crate::domain::DEFAULT_MAX_WORDS),
                style: (*style).clone(),
            }
            .sanitized()
        }
    };

    let on_fetch_models = {
        let models = models.clone();
        let models_cached_at = models_cached_at.clone();
        let models_loading = models_loading.clone();
        let models_error = models_error.clone();
        let models_seq = models_seq.clone();
        let snapshot = snapshot.clone();
        Callback::from(move |_| {
            models_error.set(None);
            models_loading.set(true);
            let my = {
                let mut seq = models_seq.borrow_mut();
                *seq += 1;
                *seq
            };
            let models = models.clone();
            let models_cached_at = models_cached_at.clone();
            let models_loading = models_loading.clone();
            let models_error = models_error.clone();
            let models_seq = models_seq.clone();
            let settings = snapshot();
            spawn_local(async move {
                if *models_seq.borrow() != my {
                    return;
                }
                match ai::fetch_models(&settings).await {
                    Ok(list) => {
                        if *models_seq.borrow() == my {
                            let cache = ModelCache {
                                fetched_at: now_ms(),
                                models: list.clone(),
                            };
                            if store::save_models_cache(&settings.base_url, &cache).is_err() {
                                // a cache miss only costs a refetch next time
                                web_sys::console::warn_1(
                                    &"Model list could not be cached in this browser.".into(),
                                );
                            }
                            models_cached_at.set(Some(cache.fetched_at));
                            models.set(list);
                        }
                    }
                    Err(e) => {
                        if *models_seq.borrow() == my {
                            models_error.set(Some(e.message()));
                        }
                    }
                }
                if *models_seq.borrow() == my {
                    models_loading.set(false);
                }
            });
        })
    };

    let on_test = {
        let test_state = test_state.clone();
        let test_seq = test_seq.clone();
        let snapshot = snapshot.clone();
        Callback::from(move |_| {
            test_state.set(TestState::Testing);
            let my = {
                let mut seq = test_seq.borrow_mut();
                *seq += 1;
                *seq
            };
            let test_state = test_state.clone();
            let test_seq = test_seq.clone();
            let settings = snapshot();
            spawn_local(async move {
                let outcome = ai::chat(&settings, "Reply with the single word: ok", "ping").await;
                if *test_seq.borrow() != my {
                    return;
                }
                test_state.set(match outcome {
                    Ok(_) => TestState::Passed,
                    Err(e) => TestState::Failed(e),
                });
            });
        })
    };

    // saving from the submit handler covers both the button and the Enter key
    let on_submit = {
        let snapshot = snapshot.clone();
        let on_save = props.on_save.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            on_save.emit(snapshot());
        })
    };

    let has_key = !api_key.trim().is_empty();
    let (status_tone, status_text) = status_line(&test_state, has_key);
    let model_listed = models.is_empty() || model.trim().is_empty() || models.contains(&*model);
    let now = now_ms();

    let set_appearance = {
        let current = props.appearance.clone();
        let on = props.on_appearance.clone();
        move |field: &'static str, value: String| {
            let mut next = current.clone();
            match field {
                "font_size" => next.font_size = value,
                "font_family" => next.font_family = value,
                "line_height" => next.line_height = value,
                _ => next.reading_width = value,
            }
            on.emit(next);
        }
    };
    let appearance_cb = |field: &'static str| {
        let set = set_appearance.clone();
        Callback::from(move |value: String| set(field, value))
    };
    let on_theme = props.on_theme.clone();

    html! {
        <div class="view settings">
            <header class="topbar">
                <button class="btn ghost" onclick={props.on_cancel.clone()}>
                    { "Back" }
                </button>
                <h1 class="brand">{ "Settings" }</h1>
                <span class="spacer" />
            </header>

            <form class="setup-form settings-form" onsubmit={on_submit}>
                <p class="eyebrow">{ "Writing intelligence" }</p>
                if let Some(error) = &props.error {
                    <div class="error-banner" role="alert">
                        <span>{ error.clone() }</span>
                    </div>
                }

                <section class="settings-section">
                    <h2 class="section-title">{ "AI provider" }</h2>
                    <div class="field">
                        <label for="settings-preset">{ "Provider" }</label>
                        <select id="settings-preset" value={(*preset).clone()} onchange={on_preset}>
                            { for PRESETS.iter().map(|p| {
                                html! {
                                    <option value={p.id} selected={*preset == p.id}>{ p.label }</option>
                                }
                            })}
                        </select>
                    </div>

                    <div class="field">
                        <label for="settings-url">{ "Base URL" }</label>
                        <input
                            id="settings-url"
                            placeholder="https://api.example.com/v1"
                            value={(*base_url).clone()}
                            oninput={on_base_url}
                        />
                    </div>

                    <div class="field">
                        <label for="settings-key">{ "API key" }</label>
                        <input
                            id="settings-key"
                            type="password"
                            autocomplete="off"
                            placeholder="stored only in this browser"
                            value={(*api_key).clone()}
                            oninput={on_api_key}
                        />
                        <small class="hint">
                            { "The key never leaves this browser except to call the provider you configured." }
                        </small>
                    </div>
                </section>

                <section class="settings-section">
                    <div class="section-head">
                        <h2 class="section-title">{ "Model" }</h2>
                        <button
                            type="button"
                            class="btn ghost small"
                            onclick={on_fetch_models}
                            disabled={*models_loading}
                        >
                            { if *models_loading { "Loading…" } else { "Refresh list" } }
                        </button>
                    </div>

                    <ModelPicker
                        model={(*model).clone()}
                        models={(*models).clone()}
                        on_select={on_model}
                    />
                    if let Some(error) = (*models_error).clone() {
                        <p class="error-text" role="alert">{ error }</p>
                    } else if !models.is_empty() {
                        <small class="hint">
                            { format!("{} models", models.len()) }
                            { models_cached_at.map(|at| format!(" · cached {}", format_updated(now, at))).unwrap_or_default() }
                        </small>
                    } else {
                        <small class="hint">{ "Refresh to load the provider's model list, or type an id below the picker." }</small>
                    }
                    if !model_listed {
                        <p class="hint warn-text" role="status">
                            { "This model id is not in the provider's published list." }
                        </p>
                    }

                    <div class={classes!("model-status", status_tone)} role="status">
                        <span class="status-dot" aria-hidden="true"></span>
                        <span>{ status_text }</span>
                    </div>

                    <div class="input-add">
                        <button
                            type="button"
                            class="btn ghost"
                            onclick={on_test}
                            disabled={*test_state == TestState::Testing}
                        >
                            { if *test_state == TestState::Testing { "Testing…" } else { "Test connection" } }
                        </button>
                        if let TestState::Failed(error) = &*test_state {
                            <span class="error-text">{ error.message() }</span>
                        }
                    </div>
                </section>

                <section class="settings-section">
                    <h2 class="section-title">{ "Writing suggestions" }</h2>
                    <div class="field-row">
                        <div class="field narrow">
                            <label for="settings-num">{ "How many" }</label>
                            <input
                                id="settings-num"
                                type="number"
                                min={MIN_SUGGESTIONS.to_string()}
                                max={MAX_SUGGESTIONS.to_string()}
                                value={(*num_suggestions).clone()}
                                oninput={text_input(&num_suggestions)}
                            />
                        </div>
                        <div class="field narrow">
                            <label for="settings-min">{ "Shortest (words)" }</label>
                            <input
                                id="settings-min"
                                type="number"
                                min={MIN_WORDS_FLOOR.to_string()}
                                max={MIN_WORDS_CEIL.to_string()}
                                step={WORD_STEP.to_string()}
                                value={(*min_words).clone()}
                                oninput={text_input(&min_words)}
                            />
                        </div>
                        <div class="field narrow">
                            <label for="settings-max">{ "Longest (words)" }</label>
                            <input
                                id="settings-max"
                                type="number"
                                min={(MIN_WORDS_FLOOR + MIN_WORD_RANGE_GAP).to_string()}
                                max={MAX_WORDS_CEIL.to_string()}
                                step={WORD_STEP.to_string()}
                                value={(*max_words).clone()}
                                oninput={text_input(&max_words)}
                            />
                        </div>
                    </div>
                    <div class="field">
                        <label for="settings-style">{ "Voice of the suggestions" }</label>
                        <select
                            id="settings-style"
                            value={(*style).clone()}
                            onchange={{
                                let style = style.clone();
                                Callback::from(move |e: web_sys::Event| {
                                    let select: HtmlSelectElement = e.target_unchecked_into();
                                    style.set(select.value());
                                })
                            }}
                        >
                            { for STYLES.iter().map(|(id, label)| html! {
                                <option value={*id} selected={*style == *id}>{ *label }</option>
                            }) }
                        </select>
                        <small class="hint">
                            { "Length and voice are also editable from the Options panel while writing." }
                        </small>
                    </div>
                </section>

                <section class="settings-section">
                    <h2 class="section-title">{ "Reading & appearance" }</h2>
                    <p class="hint">{ "These apply immediately, everywhere, and are remembered in this browser. Cancel does not undo this section — it only discards provider and writing changes." }</p>
                    <Segmented
                        label="Theme"
                        options={vec![("system", "Auto"), ("light", "Light"), ("dark", "Dark")]}
                        value={props.theme.clone()}
                        on_select={on_theme}
                    />
                    <Segmented
                        label="Text size"
                        options={FONT_SIZES.iter().map(|v| (*v, match *v {
                            "sm" => "S", "md" => "M", "lg" => "L", _ => "XL",
                        })).collect::<Vec<_>>()}
                        value={props.appearance.font_size.clone()}
                        on_select={appearance_cb("font_size")}
                    />
                    <Segmented
                        label="Typeface"
                        options={FONT_FAMILIES.iter().map(|v| (*v, match *v {
                            "serif" => "Serif", _ => "Sans",
                        })).collect::<Vec<_>>()}
                        value={props.appearance.font_family.clone()}
                        on_select={appearance_cb("font_family")}
                    />
                    <Segmented
                        label="Line spacing"
                        options={LINE_HEIGHTS.iter().map(|v| (*v, match *v {
                            "compact" => "Compact", "normal" => "Normal", _ => "Airy",
                        })).collect::<Vec<_>>()}
                        value={props.appearance.line_height.clone()}
                        on_select={appearance_cb("line_height")}
                    />
                    <Segmented
                        label="Page width"
                        options={READING_WIDTHS.iter().map(|v| (*v, match *v {
                            "narrow" => "Narrow", "normal" => "Normal", _ => "Wide",
                        })).collect::<Vec<_>>()}
                        value={props.appearance.reading_width.clone()}
                        on_select={appearance_cb("reading_width")}
                    />
                </section>

                <div class="form-actions">
                    <button type="button" class="btn ghost" onclick={props.on_cancel.clone()}>
                        { "Cancel" }
                    </button>
                    <button type="submit" class="btn primary">{ "Save" }</button>
                </div>
            </form>
        </div>
    }
}

#[derive(Properties, PartialEq)]
struct ModelPickerProps {
    model: String,
    models: Vec<String>,
    on_select: Callback<String>,
}

/// The model id is shown in a proper trigger, not a free-text box. The panel
/// offers the fetched list with a filter, plus a manual id field for models
/// the endpoint does not list.
#[function_component(ModelPicker)]
fn model_picker(props: &ModelPickerProps) -> Html {
    let open = use_state(|| false);
    let filter = use_state(String::new);
    let trigger_ref = use_node_ref();

    let toggle = {
        let open = open.clone();
        Callback::from(move |_: MouseEvent| open.set(!*open))
    };
    let close = {
        let open = open.clone();
        let trigger_ref = trigger_ref.clone();
        Callback::from(move |_: ()| {
            open.set(false);
            // closing unmounts the panel; focus must land back on the trigger
            // instead of dropping to <body>
            if let Some(button) = trigger_ref.cast::<web_sys::HtmlButtonElement>() {
                let _ = button.focus();
            }
        })
    };
    let on_panel_keydown = {
        let close = close.clone();
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Escape" {
                close.emit(());
            }
        })
    };
    let on_filter = {
        let filter = filter.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            filter.set(input.value());
        })
    };
    let on_custom = {
        let on_select = props.on_select.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            on_select.emit(input.value());
        })
    };

    let needle = filter.trim().to_lowercase();
    let visible: Vec<&String> = props
        .models
        .iter()
        .filter(|m| needle.is_empty() || m.to_lowercase().contains(&needle))
        .collect();

    html! {
        <div class="model-picker">
            <button
                type="button"
                ref={trigger_ref}
                class={classes!("model-trigger", props.model.trim().is_empty().then_some("empty"))}
                onclick={toggle}
                aria-haspopup="listbox"
                aria-controls="model-listbox"
                aria-expanded={open.to_string()}
                onkeydown={on_panel_keydown.clone()}
            >
                <span class="model-trigger-label">
                    { if props.model.trim().is_empty() { "Choose a model".to_string() } else { props.model.clone() } }
                </span>
                <span class="model-trigger-chevron" aria-hidden="true">{ "▾" }</span>
            </button>

            if *open {
                <div class="model-panel-backdrop" onclick={close.reform(|_| ())}></div>
                <div class="model-panel" onkeydown={on_panel_keydown}>
                    <input
                        class="model-filter"
                        placeholder="Filter models…"
                        value={(*filter).clone()}
                        oninput={on_filter}
                        aria-label="Filter models"
                    />
                    <ul class="model-list" id="model-listbox" role="listbox" aria-label="Provider models">
                        if visible.is_empty() {
                            <li class="model-empty">
                                { if props.models.is_empty() {
                                    "No models loaded yet. Use Refresh list, or type an id below."
                                } else {
                                    "No model matches the filter."
                                } }
                            </li>
                        }
                        { for visible.iter().map(|m| {
                            let selected = props.model == m.as_str();
                            let on_select = props.on_select.clone();
                            let close = close.clone();
                            let id = (*m).clone();
                            let free = m.ends_with(":free");
                            html! {
                                <li role="none">
                                    <button
                                        type="button"
                                        role="option"
                                        aria-selected={selected.to_string()}
                                        class={classes!("model-option", selected.then_some("selected"))}
                                        onclick={Callback::from(move |_: MouseEvent| {
                                            on_select.emit(id.clone());
                                            close.emit(());
                                        })}
                                    >
                                        <span class="model-option-id">{ (*m).clone() }</span>
                                        if free { <span class="model-free">{ "free" }</span> }
                                        if selected { <span class="model-check" aria-hidden="true">{ "✓" }</span> }
                                    </button>
                                </li>
                            }
                        }) }
                    </ul>
                    <div class="model-custom">
                        <label for="model-custom-input">{ "Or enter a model id" }</label>
                        <input
                            id="model-custom-input"
                            placeholder="provider/model-id"
                            value={props.model.clone()}
                            oninput={on_custom}
                        />
                    </div>
                </div>
            }
        </div>
    }
}

fn parse_num_suggestions(raw: &str) -> usize {
    let max = crate::domain::MAX_SUGGESTIONS as i64;
    match raw.trim().parse::<i64>() {
        Ok(value) => value.clamp(MIN_SUGGESTIONS as i64, max) as usize,
        Err(_) => Settings::default().num_suggestions,
    }
}

fn parse_u32(raw: &str, fallback: u32) -> u32 {
    raw.trim().parse::<u32>().unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestion_counts_are_clamped_and_invalid_input_uses_default() {
        assert_eq!(parse_num_suggestions("0"), 1);
        assert_eq!(parse_num_suggestions("-4"), 1);
        assert_eq!(parse_num_suggestions("1"), 1);
        assert_eq!(parse_num_suggestions("8"), 8);
        assert_eq!(parse_num_suggestions("999"), 8);
        assert_eq!(
            parse_num_suggestions(""),
            Settings::default().num_suggestions
        );
        assert_eq!(
            parse_num_suggestions("nope"),
            Settings::default().num_suggestions
        );
        assert_eq!(parse_u32(" 120 ", 1), 120);
        assert_eq!(parse_u32("nope", 7), 7);
    }

    #[test]
    fn status_line_distinguishes_key_states() {
        let (tone, text) = status_line(&TestState::Idle, false);
        assert_eq!(tone, "warn");
        assert!(text.contains("offline"));
        assert_eq!(status_line(&TestState::Idle, true).0, "idle");
        assert_eq!(status_line(&TestState::Testing, true).0, "busy");
        assert_eq!(status_line(&TestState::Passed, true).0, "ok");

        let unauthorized = TestState::Failed(AiError::Status {
            code: 401,
            detail: "no".to_string(),
        });
        let (tone, text) = status_line(&unauthorized, true);
        assert_eq!(tone, "danger");
        assert!(text.contains("rejected"));

        let limited = TestState::Failed(AiError::Status {
            code: 429,
            detail: "slow down".to_string(),
        });
        let (tone, text) = status_line(&limited, true);
        assert_eq!(tone, "warn");
        assert!(text.contains("Rate limited"));

        let offline = TestState::Failed(AiError::NoKey);
        assert_eq!(status_line(&offline, false).0, "danger");
    }
}
