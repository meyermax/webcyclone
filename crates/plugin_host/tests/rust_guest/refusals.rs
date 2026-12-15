//! What the host does not take for a version in Rust (docs/decisions/0125, 0126): not a component of the world, another
//! version of the contract, bytes other than the checked ones, a module that imports files or sockets of WASI. Each is
//! refused before any of it runs, and every call of the plugin ends with why.

use super::*;

/// The bytes with every `from` replaced by `to` of the same length: the names of a component are its strings.
fn renamed(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let (from, to) = (from.as_bytes(), to.as_bytes());
    let mut out = bytes.to_vec();
    let mut found = 0;
    let mut at = 0;
    while let Some(index) = out[at..]
        .windows(from.len())
        .position(|window| window == from)
    {
        out[at + index..at + index + from.len()].copy_from_slice(to);
        at += index + from.len();
        found += 1;
    }
    assert!(
        found > 0,
        "{} is in the module",
        String::from_utf8_lossy(from)
    );
    out
}

/// What a plugin of `code` answers: the load and a command end with the same error, and no instance was made.
fn refused(code: Code) -> ApiError {
    let host = host();
    let test = core();
    let plugin = running(&host, &test, "acme.faults", code);
    let error = block_on(plugin.activate()).expect_err("refused");
    let again = command(&plugin, "acme.faults.count").expect_err("refused");
    assert_eq!(again, error, "every call ends with it");
    assert_eq!(plugin.instances(), 0, "nothing of it ran");
    assert_eq!(error.place, "plugin acme.faults", "{error:?}");
    error
}

/// AG-14 (docs/decisions/0125, 0126): bytes that are not a component, and a component that is not a plugin of the world
/// — it lacks an export of the world — are `plugin.module-refused`.
#[test]
fn ag14_a_module_that_is_not_a_plugin_of_the_world_is_refused() {
    let error = refused(Code::Module(Module::of(b"\0asm not a component".to_vec())));
    assert_eq!(error.code, "plugin.module-refused", "{error:?}");
    assert!(error.message.contains("not a WASM component"), "{error:?}");

    let other = renamed(FAULTS, "plugin/command-handler@", "plugin/command-handlex@");
    let error = refused(Code::Module(Module::of(other)));
    assert_eq!(error.code, "plugin.module-refused", "{error:?}");
    assert!(
        error
            .message
            .contains("not a plugin of the world webcyclone:engine/plugin-engine"),
        "{error:?}"
    );
    assert!(
        error.message.contains("command-handler"),
        "what does not fit: {error:?}"
    );
}

/// AG-14, PL-4 (docs/decisions/0125, risk 6 of the plan): a module built for another version of the contract is
/// `port.other-contract` with both versions — a later compatible one as well as an incompatible one: the plugin is
/// ported again for the contract of the host.
#[test]
fn ag14_pl4_a_module_of_another_version_of_the_contract_is_refused() {
    let host = webcyclone_core::api::VERSION;
    assert_eq!(host, "0.4.2", "the renames below are of the same length");
    for version in ["0.4.3", "0.5.0", "0.4.1"] {
        let other = renamed_versions(FAULTS, version);
        let error = refused(Code::Module(Module::of(other)));
        assert_eq!(error.code, "port.other-contract", "{version}: {error:?}");
        assert!(
            error
                .message
                .contains(&format!("webcyclone:plugin@{version}"))
                && error
                    .message
                    .contains("the host has webcyclone:plugin@0.4.2"),
            "{error:?}"
        );
    }
}

/// The names `webcyclone:plugin/<interface>@0.4.2` of a module with another version.
fn renamed_versions(bytes: &[u8], version: &str) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let prefix = b"webcyclone:plugin/";
    let mut at = 0;
    let mut found = 0;
    while let Some(index) = out[at..]
        .windows(prefix.len())
        .position(|window| window == prefix)
    {
        let start = at + index + prefix.len();
        let name = out[start..]
            .iter()
            .position(|byte| *byte == b'@')
            .map(|end| start + end);
        if let Some(end) = name
            && out[end + 1..].starts_with(b"0.4.2")
        {
            out[end + 1..end + 6].copy_from_slice(version.as_bytes());
            found += 1;
        }
        at = start;
    }
    assert!(found > 0, "the module names the contract");
    out
}

/// AG-14, SEC-2 (docs/decisions/0126): the host runs only the bytes that were checked — the SHA-256 the gate of the port
/// has in its record —; a module changed after, by a byte, is `plugin.module-refused`.
#[test]
fn ag14_sec2_a_module_whose_bytes_are_not_the_checked_ones_is_refused() {
    let checked = Module::of(FAULTS.to_vec());
    let mut changed = FAULTS.to_vec();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    let error = refused(Code::Module(Module::new(checked.sha256(), changed)));
    assert_eq!(error.code, "plugin.module-refused", "{error:?}");
    assert!(
        error.message.contains("not the ones that were checked")
            && error.message.contains(checked.sha256()),
        "{error:?}"
    );
    // The same bytes with their SHA-256 load.
    let host = host();
    let test = core();
    let plugin = running(
        &host,
        &test,
        "acme.faults",
        Code::Module(Module::new(
            &checked.sha256().to_uppercase(),
            FAULTS.to_vec(),
        )),
    );
    block_on(plugin.activate()).expect("the checked bytes load");
}

/// SEC-1 (docs/decisions/0124, decision 8; 0126): a module that imports the files or the sockets of WASI — it calls
/// `std::fs` or `std::net` — is refused with the name of the interface: the host does not link them.
#[test]
fn sec1_a_module_that_imports_files_or_sockets_of_wasi_is_refused() {
    for (bytes, interface) in [
        (WASI_FILES, "wasi:filesystem/"),
        (WASI_NETWORK, "wasi:sockets/"),
    ] {
        let error = refused(module(bytes));
        assert_eq!(error.code, "plugin.module-refused", "{error:?}");
        assert!(
            error
                .message
                .contains(&format!("the module imports `{interface}")),
            "{interface}: {error:?}"
        );
    }
}
