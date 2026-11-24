//! Where the value of the setting `ui.theme` is.

use std::sync::{Mutex, PoisonError};

use webcyclone_core::{
    Calls,
    api::{BoxFuture, errors::ApiError},
};

/// Key of the setting: the id of the current theme, empty for the standard look.
pub const THEME_SETTING: &str = "ui.theme";

/// The value of the setting `ui.theme`, behind the settings of the application.
pub trait ThemeSetting: Send + Sync + 'static {
    /// The current value, from memory.
    fn get(&self) -> String;

    /// Changes the value. Whoever keeps it reports the change with
    /// [`Calls::setting_changed`], as for any other setting.
    fn set(&self, theme: String) -> BoxFuture<'_, Result<(), ApiError>>;
}

/// The value lives as long as the application.
pub struct MemoryThemeSetting {
    calls: Calls,
    value: Mutex<String>,
}

impl MemoryThemeSetting {
    pub fn new(calls: Calls) -> Self {
        Self {
            calls,
            value: Mutex::default(),
        }
    }
}

impl ThemeSetting for MemoryThemeSetting {
    fn get(&self) -> String {
        let value = self.value.lock().unwrap_or_else(PoisonError::into_inner);
        value.clone()
    }

    fn set(&self, theme: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let mut value = self.value.lock().unwrap_or_else(PoisonError::into_inner);
            value.clone_from(&theme);
            drop(value);
            let changed = self.calls.setting_changed(THEME_SETTING, theme.into())?;
            changed.detach();
            Ok(())
        })
    }
}
