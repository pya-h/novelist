use yew::prelude::*;

mod story_form;
mod story_writer;
mod suggestion_engine;

#[function_component(App)]
fn app() -> Html {
    let story_info = use_state(|| None);
    let paragraphs = use_state(|| vec![]);

    html! {
        <div class="container">
            <h1>{ "Yew Novelist" }</h1>
            if story_info.is_none() {
                <story_form::StoryForm on_submit={Callback::from(move |info| story_info.set(info))} />
            } else if let Some(info) = story_info.as_ref() {
                <story_writer::StoryWriter
                    story_info={info.clone()}
                    paragraphs={paragraphs.clone()}
                    set_paragraphs={paragraphs.setter().clone()}
                />
            }
        </div>
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    yew::Renderer::<App>::new().render();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!(
        "This is a WebAssembly (Yew) app. Run it with `trunk serve` (or build for wasm32-unknown-unknown)."
    );
}
