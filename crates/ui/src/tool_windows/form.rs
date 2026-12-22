//! The fields of a form that a plugin gives (PL-9): what the user has in them, what the core checks while the
//! user types (a required field, a number, its limits, a whole number) and the arguments of the command of the
//! button. The plugin is not called while the user types. Nothing here draws or calls a plugin.

use super::text::SharedString;
use webcyclone_core::api::{
    commands::{Argument, Parameter},
    tool_windows::{FieldKind, FormContent},
    values::{Value, ValueKind},
};

use super::elements::{Texts, single_line};

/// A field as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Field {
    /// The name of the argument.
    pub(super) id: SharedString,
    /// In the language of the interface, as the other texts.
    pub(super) label: SharedString,
    pub(super) description: Option<SharedString>,
    pub(super) required: bool,
    pub(super) kind: Kind,
    /// Why the plugin did not take the value.
    pub(super) plugin_error: Option<SharedString>,
    pub(super) value: Input,
    /// The user changed it since the plugin gave it: it stays when the plugin gives the form again.
    changed: bool,
    /// Its problem is shown: the user changed it or pressed the button.
    shown: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Text {
        placeholder: Option<SharedString>,
    },
    Number {
        min: Option<f64>,
        max: Option<f64>,
        integer: bool,
        /// The parameter of the command takes a whole number.
        integer_argument: bool,
    },
    Check,
    /// The values and what they say.
    Choice(Vec<(String, SharedString)>),
}

/// What the user has in a field.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Input {
    Text(String),
    /// As it is typed.
    Number(String),
    Check(bool),
    /// The index of a choice.
    Choice(Option<usize>),
}

/// Why the button does not run the command with a field.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Problem {
    Required,
    NotANumber,
    NotWhole,
    Below(f64),
    Above(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Form {
    pub(super) fields: Vec<Field>,
    pub(super) submit_title: SharedString,
    pub(super) command: String,
}

/// The texts of the resources of the plugin by their keys, in the language of the interface (QA-4).
pub(super) type Keys = dyn Fn(&str) -> String + Send + Sync;

impl Form {
    /// The core has checked the form against the parameters of its command.
    pub(super) fn of(
        content: FormContent,
        parameters: &[Parameter],
        keys: &Keys,
        texts: &Texts,
    ) -> Self {
        let fields = content.fields.into_iter().map(|field| {
            let parameter = parameters
                .iter()
                .find(|parameter| parameter.name == field.id);
            let integer_argument =
                parameter.is_some_and(|parameter| parameter.kind == ValueKind::Integer);
            let (kind, value) = match field.kind {
                FieldKind::Text(text) => (
                    Kind::Text {
                        placeholder: text.placeholder_key.map(|key| keys(&key).into()),
                    },
                    Input::Text(text.value),
                ),
                FieldKind::Number(number) => (
                    Kind::Number {
                        min: number.min,
                        max: number.max,
                        integer: number.integer,
                        integer_argument,
                    },
                    Input::Number(number.value.map(written).unwrap_or_default()),
                ),
                FieldKind::Check(checked) => (Kind::Check, Input::Check(checked)),
                FieldKind::Choice(choice) => {
                    let index = choice.value.as_ref().and_then(|value| {
                        choice
                            .choices
                            .iter()
                            .position(|choice| choice.value == *value)
                    });
                    let choices = choice.choices.into_iter();
                    let choices =
                        choices.map(|choice| (choice.value, single_line(texts(choice.label))));
                    (Kind::Choice(choices.collect()), Input::Choice(index))
                }
            };
            Field {
                id: field.id.into(),
                label: keys(&field.label_key).into(),
                description: field.description_key.map(|key| keys(&key).into()),
                required: field.required,
                kind,
                plugin_error: field.error.map(|error| single_line(texts(error))),
                value,
                changed: false,
                shown: false,
            }
        });
        Self {
            fields: fields.collect(),
            submit_title: keys(&content.submit.title_key).into(),
            command: content.submit.command,
        }
    }

    /// The plugin gave the form again: what the user changed and did not send stays where the field is the
    /// same, an id of the same kind (`tool-window-handler.form`); a choice stays by its value.
    pub(super) fn keep_changes(&mut self, before: &Form) {
        for field in &mut self.fields {
            let old = before
                .fields
                .iter()
                .find(|old| old.id == field.id && old.changed);
            let Some(old) = old else {
                continue;
            };
            let value = match (&old.value, &old.kind, &field.kind) {
                (Input::Choice(index), Kind::Choice(old_choices), Kind::Choice(choices)) => {
                    let value = index.and_then(|index| old_choices.get(index));
                    match value {
                        None => Some(Input::Choice(None)),
                        Some((value, _)) => {
                            let index = choices.iter().position(|(choice, _)| choice == value);
                            index.map(|index| Input::Choice(Some(index)))
                        }
                    }
                }
                (value, old_kind, kind) if same_kind(old_kind, kind) => Some(value.clone()),
                _ => None,
            };
            if let Some(value) = value {
                field.value = value;
                field.changed = true;
                field.shown = old.shown;
            }
        }
    }

    /// The user changed a field.
    pub(super) fn set(&mut self, index: usize, value: Input) {
        let Some(field) = self.fields.get_mut(index) else {
            return;
        };
        if field.value != value {
            field.value = value;
            field.changed = true;
            field.shown = true;
        }
    }

    pub(super) fn index_of(&self, id: &str) -> Option<usize> {
        self.fields.iter().position(|field| field.id == id)
    }

    /// What is wrong with a field now, whether it is shown or not.
    pub(super) fn problem(&self, index: usize) -> Option<Problem> {
        let field = self.fields.get(index)?;
        let empty = match &field.value {
            Input::Text(text) | Input::Number(text) => text.trim().is_empty(),
            Input::Check(_) => false,
            Input::Choice(choice) => choice.is_none(),
        };
        if empty {
            return field.required.then_some(Problem::Required);
        }
        let (
            Kind::Number {
                min, max, integer, ..
            },
            Input::Number(text),
        ) = (&field.kind, &field.value)
        else {
            return None;
        };
        let Some(number) = parse(text) else {
            return Some(Problem::NotANumber);
        };
        if *integer && number.fract() != 0. {
            return Some(Problem::NotWhole);
        }
        if let Some(min) = min.filter(|min| number < *min) {
            return Some(Problem::Below(min));
        }
        max.filter(|max| number > *max).map(Problem::Above)
    }

    /// What is shown under a field: the problem the core found, once the user changed the field or pressed the
    /// button, else why the plugin did not take the value.
    pub(super) fn shown_problem(&self, index: usize) -> Option<Problem> {
        let field = self.fields.get(index)?;
        // An empty required field only makes the button inactive until the user empties it.
        self.problem(index).filter(|_| field.shown)
    }

    /// The button runs the command: no required field is empty and every value is what the core takes.
    pub(super) fn can_submit(&self) -> bool {
        (0..self.fields.len()).all(|index| self.problem(index).is_none())
    }

    /// The arguments of the command of the button, an empty field without its argument; `None` and the problems
    /// shown when a field is not right.
    pub(super) fn submit(&mut self) -> Option<Vec<Argument>> {
        if !self.can_submit() {
            for field in &mut self.fields {
                field.shown = true;
            }
            return None;
        }
        let arguments = self.fields.iter_mut().filter_map(|field| {
            // What was sent is not the user's change any more: the plugin may give another value.
            field.changed = false;
            let value = match (&field.value, &field.kind) {
                (Input::Text(text), _) if text.is_empty() => return None,
                (Input::Text(text), _) => Value::Text(text.clone()),
                (
                    Input::Number(text),
                    Kind::Number {
                        integer_argument, ..
                    },
                ) => {
                    let number = parse(text)?;
                    match integer_argument {
                        true => Value::Integer(number as i64),
                        false => Value::Number(number),
                    }
                }
                (Input::Number(_), _) => return None,
                (Input::Check(checked), _) => Value::Boolean(*checked),
                (Input::Choice(index), Kind::Choice(choices)) => {
                    Value::Text(choices.get((*index)?)?.0.clone())
                }
                (Input::Choice(_), _) => return None,
            };
            Some(Argument {
                name: field.id.to_string(),
                value,
            })
        });
        Some(arguments.collect())
    }
}

fn same_kind(a: &Kind, b: &Kind) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// A number as it is typed: `12.5`, `-3`, ` 7 `. An empty text is no number.
fn parse(text: &str) -> Option<f64> {
    let number = text.trim().parse::<f64>().ok()?;
    number.is_finite().then_some(number)
}

/// A number as the field shows it before the user types: `200`, `0.5`.
pub(super) fn written(number: f64) -> String {
    number.to_string()
}

#[cfg(test)]
mod tests;
