//! `settings.*` (step 5 of stage 5, AG-2, AG-3, AG-4, AG-5; docs/decisions/0092, 0097): the settings of a project and
//! changing the ones of the user through the store of the core.
//!
//! - The project of the call says whose settings — the core, its built-in plugins and its third-party ones describe
//!   them — and what is in force there; only `settings.toml` of the user is written: it is in the repository of the
//!   configuration and rolls back, while the file of the project is in the repository of the project
//!   (docs/decisions/0097, section 4). A value of the file of the project still wins in that project: the answer says
//!   so with `origin`.
//! - The value is checked by the store before anything is committed: its kind, its choices; an integer is taken where
//!   a number is expected. A setting only a person changes (`policy::CLOSED_SETTINGS`) is refused by the server
//!   already and here again.
//! - The store writes in the turn of the change (`SettingsStore::set_written`, `reset_written`): the commit is the
//!   text it wrote, not the file a moment later, and the write is not taken for the person's.

use rust_i18n::t;
use webcyclone_config_repository::Written;
use webcyclone_control_api::{
    Call, Handlers, Pending,
    commands::acting,
    policy,
    settings::{
        Choice, Setting, SettingOrigin, SettingsChangeAnswer, SettingsList, SettingsListAnswer,
        SettingsReset, SettingsSet,
    },
    types::Value,
};
use webcyclone_core::{
    SettingsLayer, SettingsStore,
    api::{
        errors::ApiError,
        settings::{Setting as Described, Settings as _},
        values::{Value as CoreValue, ValueKind},
    },
};
use webcyclone_ui::State;

use super::acting::{project_of, unless_not_registered, wait};
use crate::agent_changes;

const FILE: &str = "settings.toml";

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.main::<SettingsList>(|cx, call, input| {
        let app = project_of(cx, call)?;
        let store = &app.settings;
        let registry = &app.registry;
        let prefix = input.prefix.unwrap_or_default();
        let described = registry.all::<Described>().into_iter();
        let mut settings: Vec<Setting> = described
            .filter(|entry| entry.value.key.starts_with(&prefix))
            .map(|entry| {
                let setting = &entry.value;
                let plugin = entry.plugin.as_str();
                let value = store.get(setting.key.clone());
                Setting {
                    key: setting.key.clone(),
                    kind: setting.kind.into(),
                    default: setting.default.clone().into(),
                    value: value.unwrap_or_else(|_| setting.default.clone()).into(),
                    origin: origin_of(store, &setting.key),
                    description: registry.text(plugin, &setting.description_key, "en"),
                    choices: setting
                        .choices
                        .iter()
                        .map(|choice| Choice {
                            value: choice.value.clone().into(),
                            title: registry.text(plugin, &choice.title_key, "en"),
                        })
                        .collect(),
                    plugin: plugin.to_owned(),
                    closed: policy::may_change_described(&setting.key, setting.program)
                        .err()
                        .map(|refused| refused.code),
                }
            })
            .collect();
        settings.sort_by(|left, right| left.key.cmp(&right.key));
        Ok(SettingsListAnswer {
            settings,
            file: store
                .file(SettingsLayer::User)
                .map(|file| file.display().to_string()),
        })
    });
    handlers.long::<SettingsSet>(|cx, call, input| change(cx, call, input.key, Some(input.value)));
    handlers.long::<SettingsReset>(|cx, call, input| change(cx, call, input.key, None));
}

/// Which layer gives the value in force.
fn origin_of(store: &SettingsStore, key: &str) -> SettingOrigin {
    match store.origin(key) {
        Ok(Some(SettingsLayer::Project)) => SettingOrigin::Project,
        Ok(Some(SettingsLayer::User)) => SettingOrigin::User,
        _ => SettingOrigin::Default,
    }
}

/// Sets (`value`) or resets the setting `key` in the file of the user, as one change of the agent.
fn change(
    cx: &mut State,
    call: Call,
    key: String,
    value: Option<Value>,
) -> Pending<SettingsChangeAnswer> {
    let checked = (|| -> Result<_, ApiError> {
        let app = project_of(cx, &call)?;
        // A setting that names a program only a person changes (docs/decisions/0102).
        let program = app
            .registry
            .find::<Described>(&key)
            .is_some_and(|entry| entry.value.program);
        policy::may_change_described(&key, program)?;
        let store = app.settings.clone();
        // A setting of a plugin that is not registered now says why (review B of stage 5).
        let unknown = |error: ApiError| match error.code == "settings.unknown" {
            true => unless_not_registered(&app, "setting", &key, "settings.list", error),
            false => error,
        };
        let value = match value {
            Some(value) => {
                let kind = app
                    .registry
                    .find::<Described>(&key)
                    .map(|entry| entry.value.kind);
                Some(
                    store
                        .check(&key, core_value(value, kind))
                        .map_err(unknown)?,
                )
            }
            None => {
                store.origin(&key).map_err(unknown)?;
                None
            }
        };
        Ok((store, value))
    })();
    let (store, value) = match checked {
        Ok(checked) => checked,
        Err(error) => return Pending::ready(Err(error)),
    };
    let (method, subject) = match &value {
        Some(value) => (
            "settings.set",
            t!("agent_changes.set", key = key, value = shown(value)).into_owned(),
        ),
        None => (
            "settings.reset",
            t!("agent_changes.reset", key = key).into_owned(),
        ),
    };
    let waiting = call.clone();
    let writing = store.clone();
    let written_key = key.clone();
    let changed = agent_changes::change(
        cx,
        &call,
        method,
        &subject,
        vec![FILE.to_owned()],
        move |_root| {
            if !waiting.may_start() {
                return Err(acting::not_started(&format!("setting {written_key}")));
            }
            let written = match value {
                Some(value) => {
                    wait(writing.set_written(SettingsLayer::User, &written_key, value)?)?
                }
                None => wait(writing.reset_written(SettingsLayer::User, &written_key)?)?,
            };
            Ok(written
                .map(|text| Written {
                    path: FILE.to_owned(),
                    bytes: Some(text.into_bytes()),
                })
                .into_iter()
                .collect())
        },
    );
    Pending::new(async move {
        let applied = changed.await?;
        let value = store.get(key.clone())?;
        Ok(SettingsChangeAnswer {
            origin: origin_of(&store, &key),
            key,
            value: value.into(),
            change: applied.commit,
        })
    })
}

/// The value of the core; an integer where the setting is a number is that number.
fn core_value(value: Value, kind: Option<ValueKind>) -> CoreValue {
    match (value, kind) {
        (Value::Integer(integer), Some(ValueKind::Number)) => CoreValue::Number(integer as f64),
        (value, _) => value.into(),
    }
}

/// The value in the subject of the commit, one short line.
fn shown(value: &CoreValue) -> String {
    let text = match value {
        CoreValue::Boolean(value) => value.to_string(),
        CoreValue::Integer(value) => value.to_string(),
        CoreValue::Number(value) => value.to_string(),
        CoreValue::Text(value) => format!("{value:?}"),
        CoreValue::Texts(values) => format!("{values:?}"),
    };
    let mut chars = text.chars();
    let short: String = chars.by_ref().take(60).collect();
    match chars.next() {
        Some(_) => format!("{short}…"),
        None => short,
    }
}
