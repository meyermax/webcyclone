use std::{any::Any, collections::HashMap};

use keyring_core::{api::CredentialStoreApi, mock};

use super::*;
use crate::testing::{Gate, ManualRuntime, ThreadRuntime, wait};

fn in_memory() -> (SecretService, Arc<mock::Store>) {
    let store = mock::Store::new().unwrap();
    (SecretService::new(store.clone()), store)
}

fn of(service: &SecretService, plugin: &str) -> PluginSecrets {
    service.of(plugin, Arc::new(ThreadRuntime))
}

/// PL-14: a plugin keeps its own secrets; another plugin with the same name of a secret has another one.
#[test]
fn pl14_a_plugin_keeps_its_own_secrets() {
    let (service, store) = in_memory();
    let todo = of(&service, "acme.todo");
    let other = of(&service, "acme.other");
    assert_eq!(wait(todo.get("token".into())), Ok(None));
    wait(todo.set("token".into(), "s3cr3t".into())).unwrap();
    assert_eq!(
        wait(todo.get("token".into())).unwrap().as_deref(),
        Some("s3cr3t")
    );
    assert_eq!(
        wait(other.get("token".into())),
        Ok(None),
        "another plugin, another service"
    );
    wait(todo.set("token".into(), "next".into())).unwrap();
    assert_eq!(
        wait(todo.get("token".into())).unwrap().as_deref(),
        Some("next")
    );
    let entry = Entry::new_in_store(
        &(store.clone() as Arc<CredentialStore>),
        "WebCyclone plugin acme.todo",
        "token",
    );
    assert_eq!(
        entry.unwrap().get_password().unwrap(),
        "next",
        "the service and the account people see"
    );
    wait(todo.delete("token".into())).unwrap();
    wait(todo.delete("token".into())).unwrap();
    assert_eq!(wait(todo.get("token".into())), Ok(None));
}

/// PL-14: the names and the values of secrets have limits.
#[test]
fn pl14_names_and_values_have_limits() {
    let (service, _) = in_memory();
    let todo = of(&service, "acme.todo");
    assert_eq!(
        wait(todo.get(String::new())).unwrap_err().code,
        "secrets.invalid-name"
    );
    assert_eq!(
        wait(todo.get("a\nb".into())).unwrap_err().code,
        "secrets.invalid-name"
    );
    assert_eq!(
        wait(todo.delete("n".repeat(NAME_LIMIT + 1)))
            .unwrap_err()
            .code,
        "secrets.invalid-name"
    );
    wait(todo.set("n".repeat(NAME_LIMIT), "v".into())).unwrap();
    let big = "x".repeat(VALUE_LIMIT + 1);
    assert_eq!(
        wait(todo.set("t".into(), big)).unwrap_err().code,
        "secrets.too-big"
    );
    wait(todo.set("t".into(), "x".repeat(VALUE_LIMIT))).unwrap();
}

/// PL-14: what the keychain says goes to the plugin as an error of the contract.
#[test]
fn pl14_a_refusal_of_the_keychain_is_an_error_of_the_service() {
    let (service, store) = in_memory();
    let todo = of(&service, "acme.todo");
    wait(todo.set("token".into(), "v".into())).unwrap();
    let store: Arc<CredentialStore> = store;
    let entry = Entry::new_in_store(&store, "WebCyclone plugin acme.todo", "token").unwrap();
    let cred: &mock::Cred = entry.as_any().downcast_ref().unwrap();
    cred.set_error(StoreError::NoStorageAccess(Box::new(
        std::io::Error::other("locked"),
    )));
    let error = wait(todo.get("token".into())).unwrap_err();
    assert_eq!(error.code, "secrets.no-access");
    assert!(error.fix.contains("unlock"), "{}", error.fix);
    cred.set_error(StoreError::PlatformFailure(Box::new(
        std::io::Error::other("broken"),
    )));
    assert_eq!(
        wait(todo.set("token".into(), "w".into())).unwrap_err().code,
        "secrets.failed"
    );
    assert_eq!(
        wait(todo.get("token".into())).unwrap().as_deref(),
        Some("v"),
        "the error was for one call"
    );
}

/// A keychain that waits: the system shows its window and nobody answers.
struct Waiting {
    gate: Gate,
    inner: Arc<mock::Store>,
}

impl std::fmt::Debug for Waiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waiting")
    }
}

impl CredentialStoreApi for Waiting {
    fn vendor(&self) -> String {
        "a keychain that waits".into()
    }

    fn id(&self) -> String {
        "waiting".into()
    }

    fn build(
        &self,
        service: &str,
        user: &str,
        mods: Option<&HashMap<&str, &str>>,
    ) -> keyring_core::Result<Entry> {
        self.gate.block();
        self.inner.build(service, user, mods)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// AR-4: a call waits for the keychain at most its own limit, longer than the one of a command; the plugin
/// is not held, and the next call works once the keychain answers.
#[test]
fn ar4_a_keychain_that_does_not_answer_ends_in_the_limit() {
    let gate = Gate::new();
    let store = Arc::new(Waiting {
        gate: gate.clone(),
        inner: mock::Store::new().unwrap(),
    });
    let service = SecretService::new(store);
    let runtime = ManualRuntime::new();
    let todo = service.of("acme.todo", runtime.clone());
    assert!(CALL_LIMIT > Duration::from_secs(5), "longer than a command");
    let mut call = todo.get("token".into());
    runtime.advance(CALL_LIMIT - Duration::from_secs(1));
    assert_eq!(runtime.result(&mut call), None, "still waiting");
    runtime.advance(Duration::from_secs(1));
    let error = runtime
        .result(&mut call)
        .expect("ended by the limit")
        .unwrap_err();
    assert_eq!(error.code, "secrets.timeout");
    gate.open();
    let todo = of(&service, "acme.todo");
    wait(todo.set("token".into(), "v".into())).unwrap();
    assert_eq!(
        wait(todo.get("token".into())).unwrap().as_deref(),
        Some("v")
    );
}

/// PL-14: without a keychain, as on Linux and Windows, and in the builds of the tests, a call says so.
#[test]
fn pl14_a_build_without_a_keychain_says_so() {
    let service = SecretService::of_the_system();
    let todo = of(&service, "acme.todo");
    let error = wait(todo.get("token".into()))
        .expect_err("a build of the tests answered from a keychain: it must not reach one");
    assert_eq!(error.code, "secrets.unsupported");
    assert!(
        error.message.contains("keeps no secrets"),
        "{}",
        error.message
    );
    assert_eq!(
        wait(todo.set("token".into(), "v".into())).unwrap_err().code,
        "secrets.unsupported"
    );
}
