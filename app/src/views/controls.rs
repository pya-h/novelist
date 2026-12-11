use yew::prelude::*;

#[derive(Properties, PartialEq)]
pub(crate) struct SegmentedProps {
    pub(crate) label: &'static str,
    pub(crate) options: Vec<(&'static str, &'static str)>,
    pub(crate) value: String,
    pub(crate) on_select: Callback<String>,
}

/// A small group of mutually exclusive buttons, used for display and theme
/// preferences.
#[function_component(Segmented)]
pub(crate) fn segmented(props: &SegmentedProps) -> Html {
    html! {
        <div class="segmented-field">
            <span class="tools-label">{ props.label }</span>
            <div class="segmented" role="group" aria-label={props.label}>
                { for props.options.iter().map(|(id, label)| {
                    let selected = props.value == *id;
                    let on_select = props.on_select.clone();
                    let id = id.to_string();
                    html! {
                        <button
                            type="button"
                            class={classes!(selected.then_some("selected"))}
                            aria-pressed={selected.to_string()}
                            onclick={Callback::from(move |_| on_select.emit(id.clone()))}
                        >
                            { *label }
                        </button>
                    }
                }) }
            </div>
        </div>
    }
}
