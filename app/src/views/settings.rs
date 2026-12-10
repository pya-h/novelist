use crate::ai::{self, PRESETS};
use crate::domain::Settings;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub struct SettingsProps {
    pub settings: Settings,
    pub on_save: Callback<Settings>,
    pub on_cancel: Callback<MouseEvent>,
}

#[derive(Clone, PartialEq)]
enum TestState {
    Idle,
    Testing,
    Passed,
    Failed(String),
}

#[function_component(SettingsView)]
pub fn settings_view(props: &SettingsProps) -> Html {
    let preset = use_state(|| props.settings.preset.clone());
    let base_url = use_state(|| props.settings.base_url.clone());
    let api_key = use_state(|| props.settings.api_key.clone());
    let model = use_state(|| props.settings.model.clone());
    let num_suggestions = use_state(|| props.settings.num_suggestions.to_string());

    let models = use_state(Vec::<String>::new);
    let models_loading = use_state(|| false);
    let models_error = use_state(|| None::<String>);
    let test_state = use_state(|| TestState::Idle);

    let text_input = |state: &UseStateHandle<String>| {
        let state = state.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            state.set(input.value());
        })
    };

    let on_preset = {
        let preset = preset.clone();
        let base_url = base_url.clone();
        let model = model.clone();
        let models = models.clone();
        let models_error = models_error.clone();
        let test_state = test_state.clone();
        Callback::from(move |e: web_sys::Event| {
            let select: HtmlSelectElement = e.target_unchecked_into();
            let value = select.value();
            let chosen = ai::preset_by_id(&value);
            preset.set(value);
            base_url.set(chosen.base_url.to_string());
            model.set(chosen.default_model.to_string());
            // the fetched list and the last test belonged to the previous provider
            models.set(Vec::new());
            models_error.set(None);
            test_state.set(TestState::Idle);
        })
    };

    let snapshot = {
        let preset = preset.clone();
        let base_url = base_url.clone();
        let api_key = api_key.clone();
        let model = model.clone();
        let num_suggestions = num_suggestions.clone();
        move || {
            Settings {
                preset: (*preset).clone(),
                base_url: (*base_url).trim().to_string(),
                api_key: (*api_key).trim().to_string(),
                model: (*model).trim().to_string(),
                num_suggestions: (*num_suggestions)
                    .parse()
                    .unwrap_or_else(|_| Settings::default().num_suggestions),
            }
            .sanitized()
        }
    };

    let on_fetch_models = {
        let models = models.clone();
        let models_loading = models_loading.clone();
        let models_error = models_error.clone();
        let snapshot = snapshot.clone();
        Callback::from(move |_| {
            models_error.set(None);
            models_loading.set(true);
            let models = models.clone();
            let models_loading = models_loading.clone();
            let models_error = models_error.clone();
            let settings = snapshot();
            spawn_local(async move {
                match ai::fetch_models(&settings).await {
                    Ok(list) => models.set(list),
                    Err(e) => models_error.set(Some(e.message())),
                }
                models_loading.set(false);
            });
        })
    };

    let on_test = {
        let test_state = test_state.clone();
        let snapshot = snapshot.clone();
        Callback::from(move |_| {
            test_state.set(TestState::Testing);
            let test_state = test_state.clone();
            let settings = snapshot();
            spawn_local(async move {
                match ai::chat(&settings, "Reply with the single word: ok", "ping").await {
                    Ok(_) => test_state.set(TestState::Passed),
                    Err(e) => test_state.set(TestState::Failed(e.message())),
                }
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

    html! {
        <div class="view settings">
            <header class="topbar">
                <button class="btn ghost" onclick={props.on_cancel.clone()}>
                    { "Back" }
                </button>
                <h1 class="brand">{ "Settings" }</h1>
                <span class="spacer" />
            </header>

            <form class="setup-form" onsubmit={on_submit}>
                <div class="field">
                    <label for="settings-preset">{ "AI provider" }</label>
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
                        oninput={text_input(&base_url)}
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
                        oninput={text_input(&api_key)}
                    />
                    <small class="hint">
                        { "The key never leaves this browser except to call the provider you configured." }
                    </small>
                </div>

                <div class="field">
                    <label for="settings-model">{ "Model" }</label>
                    <div class="input-add">
                        <input
                            id="settings-model"
                            list="model-options"
                            placeholder="model id"
                            value={(*model).clone()}
                            oninput={text_input(&model)}
                        />
                        <button
                            type="button"
                            class="btn ghost"
                            onclick={on_fetch_models}
                            disabled={*models_loading}
                        >
                            { if *models_loading { "Loading…" } else { "Fetch models" } }
                        </button>
                    </div>
                    if let Some(error) = (*models_error).clone() {
                        <p class="error-text">{ error }</p>
                    } else if !models.is_empty() {
                        <small class="hint">{ format!("{} models available.", models.len()) }</small>
                    }
                    <datalist id="model-options">
                        { for models.iter().map(|m| html! { <option value={m.clone()} /> }) }
                    </datalist>
                </div>

                <div class="field narrow">
                    <label for="settings-num">{ "Suggestions per paragraph" }</label>
                    <input
                        id="settings-num"
                        type="number"
                        min="1"
                        max="8"
                        value={(*num_suggestions).clone()}
                        oninput={text_input(&num_suggestions)}
                    />
                </div>

                <div class="field">
                    <span class="label-like">{ "Connection" }</span>
                    <div class="input-add">
                        <button
                            type="button"
                            class="btn ghost"
                            onclick={on_test}
                            disabled={*test_state == TestState::Testing}
                        >
                            { "Test connection" }
                        </button>
                        { match &*test_state {
                            TestState::Idle => html! {},
                            TestState::Testing => html! { <span class="hint">{ "Testing…" }</span> },
                            TestState::Passed => html! { <span class="ok-text">{ "Connection OK." }</span> },
                            TestState::Failed(msg) => html! { <span class="error-text">{ msg.clone() }</span> },
                        } }
                    </div>
                </div>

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
