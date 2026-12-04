//! The form of a tool window, drawn by the core from what the plugin says (PL-9, AR-5): `Form` and `Field` of
//! gpui-kit 0.11.0 with `Input`, `NumberInput`, `Checkbox` and `Select`. The button checks what the core can
//! check (required, a number, its range) and runs the command of the plugin with the values as arguments:
//! the plugin is not called while the user types.

use std::{collections::HashMap, sync::Arc};

use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
    component::{
        ActiveTheme as _, IndexPath,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        form::{field, v_form},
        input::{Input, InputState, NumberInput},
        select::{Select, SelectState},
    },
    div,
};
use rust_i18n::t;

use crate::content::{FieldKind, FormContent, Label, Submitted, Value};

pub struct PluginForm {
    content: FormContent,
    inputs: HashMap<String, Entity<InputState>>,
    checks: HashMap<String, bool>,
    choices: HashMap<String, (Entity<SelectState<Vec<SharedString>>>, Vec<String>)>,
    errors: HashMap<String, SharedString>,
    pub submitted: Vec<Submitted>,
    resolve: Arc<dyn Fn(&str) -> String + Send + Sync>,
}

impl PluginForm {
    pub fn new(
        content: FormContent,
        resolve: Arc<dyn Fn(&str) -> String + Send + Sync>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut form = Self {
            content: content.clone(),
            inputs: HashMap::new(),
            checks: HashMap::new(),
            choices: HashMap::new(),
            errors: HashMap::new(),
            submitted: Vec::new(),
            resolve,
        };
        for field in &content.fields {
            if let Some(error) = &field.error {
                form.errors.insert(field.id.clone(), form.text(error));
            }
            match &field.kind {
                FieldKind::Text { value, placeholder_key } => {
                    let placeholder = placeholder_key.as_deref().map(|key| (form.resolve)(key)).unwrap_or_default();
                    let value = value.clone();
                    let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
                    form.inputs.insert(field.id.clone(), input);
                }
                FieldKind::Number { value, .. } => {
                    let value = value.map(|value| value.to_string()).unwrap_or_default();
                    let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
                    form.inputs.insert(field.id.clone(), input);
                }
                FieldKind::Check { value } => {
                    form.checks.insert(field.id.clone(), *value);
                }
                FieldKind::Choice { value, choices } => {
                    let labels: Vec<SharedString> = choices.iter().map(|(_, label)| form.text(label)).collect();
                    let values: Vec<String> = choices.iter().map(|(value, _)| value.clone()).collect();
                    let selected = value.as_ref().and_then(|value| values.iter().position(|v| v == value));
                    let state = cx.new(|cx| SelectState::new(labels, selected.map(IndexPath::new), window, cx));
                    form.choices.insert(field.id.clone(), (state, values));
                }
            }
        }
        form
    }

    fn text(&self, label: &Label) -> SharedString {
        match label {
            Label::Data(text) => text.clone().into(),
            Label::Message { key, arguments } => {
                let mut text = (self.resolve)(key);
                for (name, value) in arguments {
                    text = text.replace(&format!("%{{{name}}}"), value);
                }
                text.into()
            }
        }
    }

    /// For the probe's own driving: what typing would leave in a field.
    pub fn set_text(&mut self, id: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.inputs.get(id) {
            let text = text.to_owned();
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    pub fn set_check(&mut self, id: &str, checked: bool) {
        self.checks.insert(id.into(), checked);
    }

    pub fn error(&self, id: &str) -> Option<&SharedString> {
        self.errors.get(id)
    }

    /// The button: checks the values; when they fit, runs the command with them.
    pub fn submit(&mut self, cx: &mut Context<Self>) -> Option<Submitted> {
        self.errors.clear();
        let mut arguments = Vec::new();
        for field in &self.content.fields {
            let value = match &field.kind {
                FieldKind::Text { .. } => {
                    let text = self.inputs[&field.id].read(cx).value().to_string();
                    (!text.is_empty()).then_some(Value::Text(text))
                }
                FieldKind::Number { min, max, integer, .. } => {
                    let text = self.inputs[&field.id].read(cx).value().trim().to_string();
                    if text.is_empty() {
                        None
                    } else {
                        match text.parse::<f64>() {
                            Err(_) => {
                                self.errors.insert(field.id.clone(), t!("form.not_a_number").to_string().into());
                                continue;
                            }
                            Ok(number) if *integer && number.fract() != 0.0 => {
                                self.errors.insert(field.id.clone(), t!("form.not_an_integer").to_string().into());
                                continue;
                            }
                            Ok(number) if min.is_some_and(|min| number < min) => {
                                let min = min.unwrap_or_default().to_string();
                                self.errors.insert(field.id.clone(), t!("form.below", min = min).to_string().into());
                                continue;
                            }
                            Ok(number) if max.is_some_and(|max| number > max) => {
                                let max = max.unwrap_or_default().to_string();
                                self.errors.insert(field.id.clone(), t!("form.above", max = max).to_string().into());
                                continue;
                            }
                            Ok(number) if *integer => Some(Value::Integer(number as i64)),
                            Ok(number) => Some(Value::Number(number)),
                        }
                    }
                }
                FieldKind::Check { .. } => Some(Value::Boolean(self.checks[&field.id])),
                FieldKind::Choice { .. } => {
                    let (state, values) = &self.choices[&field.id];
                    let index = state.read(cx).selected_index(cx).map(|index| index.row);
                    index.and_then(|index| values.get(index)).map(|value| Value::Text(value.clone()))
                }
            };
            match value {
                Some(value) => arguments.push((field.id.clone(), value)),
                None if field.required => {
                    self.errors.insert(field.id.clone(), t!("form.required").to_string().into());
                }
                None => {}
            }
        }
        cx.notify();
        if !self.errors.is_empty() {
            return None;
        }
        let submitted = Submitted { command: self.content.submit.command.clone(), arguments };
        self.submitted.push(submitted.clone());
        Some(submitted)
    }
}

impl Render for PluginForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut form = v_form().label_width(gpui_kit::px(120.));
        for declared in &self.content.fields {
            let label = (self.resolve)(&declared.label_key);
            let mut row = field().required(declared.required);
            // A check box says its label itself.
            if !matches!(declared.kind, FieldKind::Check { .. }) {
                row = row.label(label);
            }
            if let Some(key) = &declared.description_key {
                row = row.description((self.resolve)(key));
            }
            let id = declared.id.clone();
            row = match &declared.kind {
                FieldKind::Text { .. } => row.child(Input::new(&self.inputs[&id])),
                FieldKind::Number { .. } => row.child(NumberInput::new(&self.inputs[&id])),
                FieldKind::Check { .. } => {
                    let checked = self.checks[&id];
                    let id_for_click = id.clone();
                    row.child(
                        Checkbox::new(SharedString::from(format!("check-{id}")))
                            .label((self.resolve)(&declared.label_key))
                            .checked(checked)
                            .on_click(cx.listener(move |form, checked: &bool, _, cx| {
                                form.checks.insert(id_for_click.clone(), *checked);
                                cx.notify();
                            })),
                    )
                }
                FieldKind::Choice { .. } => row.child(Select::new(&self.choices[&id].0)),
            };
            if let Some(error) = self.errors.get(&id) {
                row = row.child(div().text_sm().text_color(cx.theme().danger).child(error.clone()));
            }
            form = form.child(row);
        }
        let title = (self.resolve)(&self.content.submit.title_key);
        form.footer(
            Button::new("submit")
                .label(title)
                .primary()
                .on_click(cx.listener(|form, _, _, cx| {
                    form.submit(cx);
                })),
        )
    }
}
