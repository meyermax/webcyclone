//! A form in a tool window (PL-9, AR-5): the core draws the fields that the plugin gives, checks them while
//! the user types and runs the command of the plugin with their values when the user presses the button or
//! Enter in a field of one line. The plugin is not called while the user types.

use std::collections::HashMap;

use gpui_kit::{
    Anchor, AnyElement, AppContext as _, Context, ElementId, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState, NumberInput},
        menu::{DropdownMenu as _, PopupMenuItem},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};
use rust_i18n::t;
use webcyclone_core::api::{commands::Command, tool_windows::FormContent};

use super::{
    super::{
        form::{Form, Input as Value, Kind, Problem, written},
        load::Load,
    },
    Content, PADDING, ToolWindowPanel, failed, loading,
};
use crate::commands;

/// Element id of a field of a form: `field:<id>`.
pub fn form_field_id(field: &str) -> ElementId {
    ElementId::Name(format!("field:{field}").into())
}

/// Element id of the button of a form.
pub const FORM_SUBMIT_ID: &str = "form-submit";

/// Element id of what is wrong with a field, under it.
pub const FIELD_PROBLEM_ID: &str = "field-problem";

/// A form and the fields of one line that the user types into.
#[derive(Default)]
pub(super) struct FormView {
    pub(super) load: Load<Form>,
    /// By the id of the field and whether it is a number; made when the form is drawn.
    inputs: HashMap<(SharedString, bool), TextInput>,
    /// The form came: the fields take its values.
    is_new: bool,
}

struct TextInput {
    state: Entity<InputState>,
    _subscription: Subscription,
}

impl FormView {
    /// The field that takes the focus when the window gets it.
    pub(super) fn first_focus(&self, cx: &gpui_kit::App) -> Option<FocusHandle> {
        let form = self.load.ready()?;
        let field = form.fields.first()?;
        let is_number = matches!(field.kind, Kind::Number { .. });
        let input = self.inputs.get(&(field.id.clone(), is_number))?;
        Some(input.state.read(cx).focus_handle(cx))
    }
}

impl ToolWindowPanel {
    pub(super) fn request_form(&self, cx: &mut Context<Self>) {
        let call = self.calls.form(&self.entry.value.id);
        let registry = self.calls.registry().clone();
        let plugin = self.entry.plugin.to_string();
        let locale = rust_i18n::locale().to_string();
        let texts = self.texts();
        // Off the main thread, as the content of any window.
        let prepare = move |content: FormContent| {
            let command = registry.find::<Command>(&content.submit.command);
            let parameters = command.map(|command| command.value.parameters.clone());
            let keys = move |key: &str| registry.text(&plugin, key, &locale);
            Form::of(content, &parameters.unwrap_or_default(), &keys, &texts)
        };
        self.receive(call, prepare, cx, |this, form| {
            if let Content::Form(view) = &mut this.content {
                let form = form.map(|mut form| {
                    if let Some(before) = view.load.ready() {
                        form.keep_changes(before);
                    }
                    form
                });
                view.load.answer(form);
                view.is_new = true;
            }
        });
    }

    /// The fields of one line get their inputs, and the values of a form that came.
    fn prepare_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Content::Form(view) = &mut self.content else {
            return;
        };
        if !std::mem::take(&mut view.is_new) {
            return;
        }
        let Some(form) = view.load.ready() else {
            return;
        };
        let mut inputs = HashMap::new();
        for field in &form.fields {
            let (text, is_number) = match &field.value {
                Value::Text(text) => (text.clone(), false),
                Value::Number(text) => (text.clone(), true),
                Value::Check(_) | Value::Choice(_) => continue,
            };
            let key = (field.id.clone(), is_number);
            let input = match view.inputs.remove(&key) {
                Some(input) => {
                    if input.state.read(cx).value() != text {
                        input
                            .state
                            .update(cx, |state, cx| state.set_value(text, window, cx));
                    }
                    input
                }
                None => {
                    let placeholder = match &field.kind {
                        Kind::Text {
                            placeholder: Some(placeholder),
                        } => placeholder.clone(),
                        _ => SharedString::default(),
                    };
                    let state = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(placeholder)
                            .default_value(text)
                    });
                    let id = field.id.clone();
                    let subscription = cx.subscribe_in(
                        &state,
                        window,
                        move |this, state, event: &InputEvent, window, cx| match event {
                            InputEvent::Change => {
                                let text = state.read(cx).value().to_string();
                                let value = match is_number {
                                    true => Value::Number(text),
                                    false => Value::Text(text),
                                };
                                this.set_field(&id, value, cx);
                            }
                            // The default action of a form (PL-9).
                            InputEvent::PressEnter { .. } => this.submit(window, cx),
                            InputEvent::Focus | InputEvent::Blur => {}
                        },
                    );
                    TextInput {
                        state,
                        _subscription: subscription,
                    }
                }
            };
            inputs.insert(key, input);
        }
        // The fields that are gone take their inputs with them.
        view.inputs = inputs;
    }

    fn set_field(&mut self, id: &str, value: Value, cx: &mut Context<Self>) {
        let Content::Form(view) = &mut self.content else {
            return;
        };
        let Some(form) = view.load.ready_mut() else {
            return;
        };
        if let Some(index) = form.index_of(id) {
            form.set(index, value);
            cx.notify();
        }
    }

    /// The button: when the fields are right, the command of the plugin runs with their values; otherwise the
    /// user sees what is wrong.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Content::Form(view) = &mut self.content else {
            return;
        };
        let Some(form) = view.load.ready_mut() else {
            return;
        };
        let arguments = form.submit();
        let command = form.command.clone();
        cx.notify();
        if let Some(arguments) = arguments {
            commands::execute(&command, arguments, window, cx);
        }
    }

    pub(super) fn render_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.prepare_inputs(window, cx);
        let Content::Form(view) = &self.content else {
            return div().into_any_element();
        };
        let form = match view.load.content() {
            None => return loading(cx),
            Some(Err(reason)) => return failed(reason.clone(), cx),
            Some(Ok(form)) => form,
        };
        // The focus of the window goes to the first field.
        if self.focus.is_focused(window)
            && let Some(first) = view.first_focus(cx)
        {
            window.focus(&first, cx);
        }
        let fields: Vec<AnyElement> = (0..form.fields.len())
            .map(|index| self.render_field(view, form, index, cx))
            .collect();
        let title = form.submit_title.clone();
        let button = Button::new(FORM_SUBMIT_ID)
            .primary()
            .small()
            .label(title)
            .disabled(!form.can_submit())
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        v_flex()
            .id("form")
            .size_full()
            .overflow_y_scroll()
            .role(Role::Form)
            .aria_label(self.title.clone())
            .p(PADDING)
            .gap_3()
            .children(fields)
            .child(div().flex().child(button))
            .into_any_element()
    }

    fn render_field(
        &self,
        view: &FormView,
        form: &Form,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let field = &form.fields[index];
        let id = field.id.clone();
        let label = field.label.clone();
        let input = |is_number: bool| view.inputs.get(&(id.clone(), is_number));
        let control = match (&field.kind, &field.value) {
            (Kind::Text { .. }, _) => input(false).map(|input| {
                Input::new(&input.state)
                    .small()
                    .aria_label(label.clone())
                    .into_any_element()
            }),
            (Kind::Number { .. }, _) => input(true).map(|input| {
                NumberInput::new(&input.state)
                    .small()
                    .accessibility_label(label.clone())
                    .into_any_element()
            }),
            (Kind::Check, Value::Check(checked)) => {
                let id = id.clone();
                Some(
                    Checkbox::new(("check", index))
                        .label(label.clone())
                        .checked(*checked)
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            this.set_field(&id, Value::Check(*checked), cx);
                        }))
                        .into_any_element(),
                )
            }
            (Kind::Choice(choices), Value::Choice(chosen)) => {
                let shown = chosen.and_then(|chosen| choices.get(chosen));
                let shown = shown.map_or_else(
                    || t!("tool_windows.form.choose").into(),
                    |(_, label)| label.clone(),
                );
                let (choices, chosen) = (choices.clone(), *chosen);
                let panel = cx.weak_entity();
                let id = id.clone();
                Some(
                    Button::new(("choice", index))
                        .outline()
                        .small()
                        .label(shown)
                        .dropdown_caret(true)
                        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                            let choices = choices.iter().enumerate();
                            choices.fold(menu, |menu, (choice, (_, label))| {
                                let (panel, id) = (panel.clone(), id.clone());
                                let item = PopupMenuItem::new(label.clone())
                                    .checked(chosen == Some(choice))
                                    .on_click(move |_, _, cx| {
                                        let value = Value::Choice(Some(choice));
                                        let _ = panel.update(cx, |this, cx| {
                                            this.set_field(&id, value, cx);
                                        });
                                    });
                                menu.item(item)
                            })
                        })
                        .into_any_element(),
                )
            }
            _ => None,
        };
        // A check box says its label itself.
        let title = (!matches!(field.kind, Kind::Check)).then(|| {
            div()
                .flex()
                .gap_1()
                .text_size(crate::look::TEXT_SIZE)
                .child(label.clone())
                .when(field.required, |title| {
                    title.child(
                        div()
                            .id("required")
                            .text_color(theme.danger)
                            .aria_label(t!("tool_windows.form.required_mark").to_string())
                            .child("*"),
                    )
                })
        });
        let problem = form.shown_problem(index).map(|problem| match problem {
            Problem::Required => t!("tool_windows.form.required").to_string(),
            Problem::NotANumber => t!("tool_windows.form.not_a_number").to_string(),
            Problem::NotWhole => t!("tool_windows.form.not_whole").to_string(),
            Problem::Below(min) => t!("tool_windows.form.below", min = written(min)).to_string(),
            Problem::Above(max) => t!("tool_windows.form.above", max = written(max)).to_string(),
        });
        let problem = problem
            .map(SharedString::from)
            .or_else(|| field.plugin_error.clone());
        v_flex()
            .id(form_field_id(&field.id))
            .test_support()
            .role(Role::Group)
            .aria_label(label)
            .when_some(field.description.clone(), |field, description| {
                field.aria_description(description)
            })
            .gap_1()
            .children(title)
            .children(control)
            .when_some(field.description.clone(), |field, description| {
                field.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(description),
                )
            })
            .when_some(problem, |field, problem| {
                field.child(
                    div()
                        .id(FIELD_PROBLEM_ID)
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(problem.clone())
                        .text_xs()
                        .text_color(theme.danger)
                        .child(problem),
                )
            })
            .into_any_element()
    }
}
