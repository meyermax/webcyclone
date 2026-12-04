//! The service of secrets of third-party plugins (PL-14): a plugin keeps its own tokens in the keychain of the
//! system, never in its folder, its data store or a recording (AG-10).
//!
//! The seam for tests is the store of `keyring-core`: the product gives the store of the system, tests give the
//! store in memory (`keyring_core::mock`). This probe never builds an entry of the store of the system.

use std::sync::Arc;

use keyring_core::{CredentialStore, Entry, Error};

/// Where the secrets of all plugins are: one service a plugin, the name of the secret as the account. Another
/// plugin cannot name the service of this one: the host fills it from the caller.
pub struct Secrets {
    store: Arc<CredentialStore>,
}

/// An error of the service: the code of the contract (AG-6) and what the store said.
#[derive(Debug, PartialEq, Eq)]
pub struct SecretError {
    pub code: &'static str,
    pub message: String,
}

/// A name of a secret: what a plugin calls it.
const MAX_NAME: usize = 128;
/// A token, a key, a password: not a file.
const MAX_VALUE: usize = 16 * 1024;

impl Secrets {
    pub fn new(store: Arc<CredentialStore>) -> Self {
        Self { store }
    }

    /// The keychain of macOS, the login keychain of the user. Not called by this probe: it would touch the
    /// keychain of the owner (decision 0068). The product calls it once, on the first call of a plugin with
    /// the permission `secrets`.
    #[cfg(target_os = "macos")]
    pub fn of_the_system() -> Result<Self, SecretError> {
        let store = apple_native_keyring_store::keychain::Store::new().map_err(|error| from_store(&error))?;
        Ok(Self::new(store))
    }

    fn entry(&self, plugin: &str, name: &str) -> Result<Entry, SecretError> {
        if name.is_empty() || name.len() > MAX_NAME || name.chars().any(char::is_control) {
            return Err(SecretError { code: "secrets.invalid-name", message: format!("`{name}` is not a name of a secret") });
        }
        Entry::new_in_store(&self.store, &service(plugin), name).map_err(|error| from_store(&error))
    }

    pub fn get(&self, plugin: &str, name: &str) -> Result<Option<String>, SecretError> {
        match self.entry(plugin, name)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(from_store(&error)),
        }
    }

    pub fn set(&self, plugin: &str, name: &str, value: &str) -> Result<(), SecretError> {
        if value.len() > MAX_VALUE {
            return Err(SecretError { code: "secrets.too-big", message: format!("{} bytes, at most {MAX_VALUE}", value.len()) });
        }
        self.entry(plugin, name)?.set_password(value).map_err(|error| from_store(&error))
    }

    pub fn delete(&self, plugin: &str, name: &str) -> Result<(), SecretError> {
        match self.entry(plugin, name)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(from_store(&error)),
        }
    }
}

/// The service of a plugin in the keychain: what Keychain Access shows to people.
pub fn service(plugin: &str) -> String {
    format!("WebCyclone plugin {plugin}")
}

fn from_store(error: &Error) -> SecretError {
    let code = match error {
        Error::NoStorageAccess(_) => "secrets.no-access",
        Error::PlatformFailure(_) => "secrets.system",
        Error::TooLong(..) | Error::Invalid(..) | Error::BadEncoding(_) | Error::BadDataFormat(..) => "secrets.invalid",
        _ => "secrets.system",
    };
    SecretError { code, message: error.to_string() }
}

#[cfg(test)]
mod tests {
    use keyring_core::mock;

    use super::*;

    fn secrets() -> Secrets {
        Secrets::new(mock::Store::new().unwrap())
    }

    #[test]
    fn pl14_a_plugin_keeps_its_own_secrets() {
        let secrets = secrets();
        assert_eq!(secrets.get("acme.todo", "token"), Ok(None));
        secrets.set("acme.todo", "token", "s3cr3t").unwrap();
        assert_eq!(secrets.get("acme.todo", "token").unwrap().as_deref(), Some("s3cr3t"));
        assert_eq!(secrets.get("acme.other", "token"), Ok(None), "another plugin has another service");
        secrets.set("acme.todo", "token", "next").unwrap();
        assert_eq!(secrets.get("acme.todo", "token").unwrap().as_deref(), Some("next"));
        secrets.delete("acme.todo", "token").unwrap();
        secrets.delete("acme.todo", "token").unwrap();
        assert_eq!(secrets.get("acme.todo", "token"), Ok(None));
    }

    #[test]
    fn pl14_names_and_sizes_have_limits() {
        let secrets = secrets();
        assert_eq!(secrets.get("acme.todo", "").unwrap_err().code, "secrets.invalid-name");
        assert_eq!(secrets.get("acme.todo", "a\nb").unwrap_err().code, "secrets.invalid-name");
        assert_eq!(secrets.set("acme.todo", "t", &"x".repeat(MAX_VALUE + 1)).unwrap_err().code, "secrets.too-big");
    }

    #[test]
    fn pl14_a_failure_of_the_store_is_an_error_of_the_service() {
        let secrets = secrets();
        let entry = secrets.entry("acme.todo", "token").unwrap();
        let cred: &mock::Cred = entry.as_any().downcast_ref().unwrap();
        cred.set_error(Error::NoStorageAccess(Box::new(std::io::Error::other("locked"))));
        assert_eq!(secrets.get("acme.todo", "token").unwrap_err().code, "secrets.no-access");
        assert_eq!(secrets.get("acme.todo", "token"), Ok(None), "the error was for one call");
    }
}
