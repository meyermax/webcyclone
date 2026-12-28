//! A form in a tool window (PL-9, AR-5, docs/decisions/0074, 0157): the core draws the fields that the plugin gives,
//! checks them while the person types and runs the command of the plugin with their values when they press the button
//! or Enter in a field of one line. The plugin is not called while the person types.

use rune::{El, TextStyle, Tx, col, row, text, text_input};
use rust_i18n::t;
use webcyclone_view_api::{Look, Says as _};

use super::{
    Panel,
    form::{Form, Input, Kind, Problem, written},
    panel::{Content, FormState},
    view::{check_box, message},
};
use crate::{
    icons,
    look::{CHEVRON_SIZE, PADDING},
    scroll_bars, surface,
    theme::TEXT_SIZE,
    window::State,
};

/// The key of a field of a form.
pub fn field_key(window: &str, field: &str) -> String {
    format!("tool-window-field-{window}-{field}")
}

/// The key of the control of a field: the text input, the check box, the choice.
pub fn input_key(window: &str, field: &str) -> String {
    format!("tool-window-input-{window}-{field}")
}

/// The key of the button of a form.
pub fn submit_key(window: &str) -> String {
    format!("tool-window-submit-{window}")
}

/// The key of what is wrong with a field, under it.
pub fn problem_key(window: &str, field: &str) -> String {
    format!("tool-window-problem-{window}-{field}")
}

/// The form, or what says why there is none.
pub(super) fn form(panel: &Panel, state: &FormState, look: &Look) -> El {
    let form = match state.load.content() {
        None => {
            return message(
                t!("tool_windows.loading").into_owned(),
                look.muted(),
                "status",
            );
        }
        Some(Err(reason)) => return message(reason.to_string(), look.color(error()), "alert"),
        Some(Ok(form)) => form,
    };
    let window = panel.id();
    let mut fields = col()
        .key(format!("tool-window-form-{window}"))
        .role("form")
        .label(panel.title.clone())
        .w_full()
        .grow(1.)
        .min_h(0.)
        .padding(PADDING)
        .gap(12.)
        .scroll(rune::ScrollSpec::default());
    for index in 0..form.fields.len() {
        fields = fields.child(field(window, form, index, state, look));
    }
    let can_submit = form.can_submit();
    let submitted = window.to_owned();
    let mut button = row()
        .key(submit_key(window))
        .role("button")
        .label(form.submit_title.to_string())
        .disabled(!can_submit)
        .self_start()
        .h(26.)
        .px(12.)
        .center()
        .radius(6.)
        .fill(if can_submit {
            look.accent()
        } else {
            look.border()
        })
        .child(
            text(form.submit_title.to_string())
                .color(look.color(webcyclone_core::api::themes::ColorRole::AccentForeground)),
        );
    if can_submit {
        button = button.on_press(move |s: &mut State, _tx: &mut Tx| submit(s, &submitted));
    }
    scroll_bars::down(fields.child(button), look)
}

fn error() -> webcyclone_core::api::themes::ColorRole {
    webcyclone_core::api::themes::ColorRole::Error
}

/// One field: its label with the mark of a required one, its control, its description and what is wrong with it.
fn field(window: &str, form: &Form, index: usize, state: &FormState, look: &Look) -> El {
    let field = &form.fields[index];
    let id = field.id.to_string();
    let label = field.label.to_string();
    let control = match (&field.kind, &field.value) {
        (Kind::Text { .. } | Kind::Number { .. }, _) if state.inputs.contains_key(&id) => {
            let is_number = matches!(field.kind, Kind::Number { .. });
            let placeholder = placeholder_of(&field.kind).unwrap_or_default();
            let edit = &state.inputs[&id];
            Some(text_field(
                window,
                &id,
                &label,
                is_number,
                &placeholder,
                edit,
                look,
            ))
        }
        (Kind::Check, Input::Check(checked)) => {
            let (window, field) = (window.to_owned(), id.clone());
            let checked = *checked;
            Some(
                row()
                    .key(input_key(&window, &field))
                    .gap(6.)
                    .center_y()
                    .child(check_box(checked, look).label(label.clone()))
                    .child(text(label.clone()).color(look.panel_text()))
                    .on_press(move |s: &mut State, _tx: &mut Tx| {
                        if let Some(panel) = s.tool_windows.panels.get_mut(&window) {
                            panel.set_field(&field, Input::Check(!checked));
                            panel.version = panel.version.wrapping_add(1);
                        }
                    }),
            )
        }
        (Kind::Choice(choices), Input::Choice(chosen)) => {
            Some(choice(window, &id, &label, choices, *chosen, state, look))
        }
        _ => None,
    };
    let mut title = row().gap(4.);
    // A check box says its label itself.
    if !matches!(field.kind, Kind::Check) {
        title = title.child(text(label.clone()).color(look.panel_text()));
        if field.required {
            let mark = t!("tool_windows.form.required_mark").into_owned();
            title = title.child(text("*").label(mark).color(look.color(error())));
        }
    }
    let problem = form.shown_problem(index).map(|problem| match problem {
        Problem::Required => t!("tool_windows.form.required").into_owned(),
        Problem::NotANumber => t!("tool_windows.form.not_a_number").into_owned(),
        Problem::NotWhole => t!("tool_windows.form.not_whole").into_owned(),
        Problem::Below(min) => t!("tool_windows.form.below", min = written(min)).into_owned(),
        Problem::Above(max) => t!("tool_windows.form.above", max = written(max)).into_owned(),
    });
    let problem = problem.or_else(|| field.plugin_error.as_ref().map(ToString::to_string));
    let mut group = col()
        .key(field_key(window, &id))
        .role("group")
        .label(label)
        .w_full()
        .gap(4.)
        .child(title)
        .children(control);
    if let Some(description) = &field.description {
        group = group
            .description(description.to_string())
            .child(text(description.to_string()).color(look.muted()).wrap());
    }
    if let Some(problem) = problem {
        group = group.child(
            text(problem.clone())
                .key(problem_key(window, &id))
                .role("alert")
                .label(problem)
                .color(look.color(error())),
        );
    }
    group
}

fn placeholder_of(kind: &Kind) -> Option<String> {
    match kind {
        Kind::Text { placeholder } => placeholder.as_ref().map(ToString::to_string),
        _ => None,
    }
}

/// A field of one line for a text or a number: what the person types is checked at once; Enter presses the button.
fn text_field(
    window: &str,
    id: &str,
    label: &str,
    is_number: bool,
    placeholder: &str,
    edit: &rune::TextEdit,
    look: &Look,
) -> El {
    let lens = (window.to_owned(), id.to_owned());
    let changed = lens.clone();
    let submitted = window.to_owned();
    let input = text_input(edit, TextStyle::new(TEXT_SIZE, 400.))
        .key(input_key(window, id))
        .label(label.to_owned())
        .single_line()
        .grow(1.)
        .color(look.panel_text())
        .placeholder(placeholder.to_owned(), look.muted())
        .on_edit_opt(move |s: &mut State| {
            let panel = s.tool_windows.panels.get_mut(&lens.0)?;
            match &mut panel.content {
                Content::Form(state) => state.inputs.get_mut(&lens.1),
                _ => None,
            }
        })
        .on_input_change(move |s: &mut State, _tx: &mut Tx| {
            let Some(panel) = s.tool_windows.panels.get_mut(&changed.0) else {
                return;
            };
            let Content::Form(state) = &panel.content else {
                return;
            };
            let Some(text) = state.inputs.get(&changed.1).map(|edit| edit.text.clone()) else {
                return;
            };
            let value = match is_number {
                true => Input::Number(text),
                false => Input::Text(text),
            };
            panel.set_field(&changed.1, value);
            panel.version = panel.version.wrapping_add(1);
        })
        .on_submit(move |s: &mut State, _tx: &mut Tx| submit(s, &submitted));
    // The box has the height, the text stands in its middle.
    surface::field_box(false, look)
        .w_full()
        .h(26.)
        .px(8.)
        .child(input)
}

/// A choice: the chosen one, and the list of the others under it while it is open.
fn choice(
    window: &str,
    id: &str,
    label: &str,
    choices: &[(String, super::text::SharedString)],
    chosen: Option<usize>,
    state: &FormState,
    look: &Look,
) -> El {
    let shown = chosen.and_then(|chosen| choices.get(chosen)).map_or_else(
        || t!("tool_windows.form.choose").into_owned(),
        |(_, label)| label.to_string(),
    );
    let open = state.open_choice.as_deref() == Some(id);
    let (toggled, field) = (window.to_owned(), id.to_owned());
    let button = row()
        .key(input_key(window, id))
        .role("combobox")
        .label(label.to_owned())
        .a11y_value(shown.clone())
        .expanded(open)
        .self_start()
        .h(26.)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(5.)
        .border(1., look.field_border())
        .child(text(shown).color(look.panel_text()))
        .child(icons::chevron(true).element(look.dark, CHEVRON_SIZE, None))
        .on_press(move |s: &mut State, _tx: &mut Tx| {
            if let Some(panel) = s.tool_windows.panels.get_mut(&toggled)
                && let Content::Form(state) = &mut panel.content
            {
                state.open_choice = match state.open_choice.as_deref() == Some(field.as_str()) {
                    true => None,
                    false => Some(field.clone()),
                };
                panel.version = panel.version.wrapping_add(1);
            }
        });
    if !open {
        return button;
    }
    let mut list = col()
        .key(format!("{}-choices", input_key(window, id)))
        .role("listbox")
        .label(label.to_owned())
        .self_start()
        .min_w(160.)
        .padding(4.)
        .radius(6.)
        .fill(look.popup())
        .border(1., look.line_on(look.popup()));
    for (index, (value, words)) in choices.iter().enumerate() {
        let (window, field) = (window.to_owned(), id.to_owned());
        let selected = chosen == Some(index);
        list = list.child(
            row()
                .key(format!("{}-choice-{value}", input_key(&window, &field)))
                .role("option")
                .label(words.to_string())
                .says_selected(selected)
                .h(24.)
                .px(8.)
                .center_y()
                .radius(4.)
                .hover(look.hover())
                .child(text(words.to_string()).color(look.panel_text()))
                .on_press(move |s: &mut State, _tx: &mut Tx| {
                    if let Some(panel) = s.tool_windows.panels.get_mut(&window) {
                        panel.set_field(&field, Input::Choice(Some(index)));
                        if let Content::Form(state) = &mut panel.content {
                            state.open_choice = None;
                        }
                        panel.version = panel.version.wrapping_add(1);
                    }
                }),
        );
    }
    col().gap(2.).child(button).child(list)
}

/// The button, or Enter in a field: the command of the plugin with the values when they pass the checks; otherwise
/// every problem is shown and the focus stays.
fn submit(s: &mut State, window: &str) {
    let Some(project) = s.project.clone() else {
        return;
    };
    if let Some(panel) = s.tool_windows.panels.get_mut(window) {
        panel.submit(&project.runner);
        panel.version = panel.version.wrapping_add(1);
    }
    super::acts_in(s, window);
}
