//! The settings of the view of the code: how its modules read them, and how a menu changes one.

use webcyclone_core::{
    SettingsLayer, SettingsStore,
    api::{settings::Settings as _, values::Value},
};

use crate::{editor::language::tools, window::State};

pub fn is_on(settings: &SettingsStore, key: &str) -> bool {
    matches!(settings.get(key.into()), Ok(Value::Boolean(true)))
}

/// The choice of a setting that has some.
pub fn choice(settings: &SettingsStore, key: &str) -> String {
    match settings.get(key.into()) {
        Ok(Value::Text(choice)) => choice,
        _ => String::new(),
    }
}

/// Whether a setting that is a list of names has the name.
pub fn is_among(settings: &SettingsStore, key: &str, name: &str) -> bool {
    matches!(settings.get(key.into()), Ok(Value::Texts(names)) if names.iter().any(|of| of == name))
}

/// The value of such a setting with one name more.
pub fn with(settings: &SettingsStore, key: &str, name: &str) -> Value {
    let mut names = match settings.get(key.into()) {
        Ok(Value::Texts(names)) => names,
        _ => Vec::new(),
    };
    if !names.iter().any(|of| of == name) {
        names.push(name.to_owned());
    }
    Value::Texts(names)
}

/// Turns a setting that is on or off the other way.
pub fn toggle(s: &mut State, key: &str) {
    let link = s.editor.link.as_ref();
    let was_on = link.is_some_and(|link| is_on(&link.settings, key));
    set(s, key, Value::Boolean(!was_on));
}

/// A person chose a value in a menu: it goes where the value is now, so that the change is seen, as in the window of the
/// settings.
pub fn set(s: &mut State, key: &str, value: Value) {
    let Some(settings) = s.editor.link.as_ref().map(|link| link.settings.clone()) else {
        return;
    };
    let layer = settings.origin(key).ok().flatten();
    let layer = layer.unwrap_or(SettingsLayer::User);
    match settings.set(layer, key, value) {
        Ok(call) => call.detach(),
        Err(error) => tools::say(&mut s.editor, error.message),
    }
}
