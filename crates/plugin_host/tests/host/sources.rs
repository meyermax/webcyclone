//! The code of a plugin: its modules, bytecode, exceptions with their places.

use super::*;

fn activate(plugin: &RunningPlugin) -> Result<(), ApiError> {
    block_on(plugin.activate())
}

fn compile(host: &PluginHost, name: &str) -> Vec<u8> {
    let (_test, services) = core();
    block_on(host.compile("acme.compiled", services, files(name), "main.js")).expect("it compiles")
}

/// PL-21: the plugin compiled to bytecode inside an instance of the engine is loaded from the bytecode and
/// does what it does from its source.
#[test]
fn pl21_a_plugin_is_activated_from_bytecode_and_behaves_as_from_source() {
    let host = new_host();
    let bytecode = compile(&host, "hello");
    assert_eq!(&bytecode[..4], b"WCBC");
    let (test, services) = core();
    let settings = webcyclone_core::testing::plugin(
        "hello",
        vec![webcyclone_core::testing::setting("hello.name", "Ada").into()],
    );
    test.registry
        .register(settings, webcyclone_core::TrustLevel::BuiltIn)
        .expect("the setting");
    let plugin = host.plugin("acme.hello", Code::Bytecode(bytecode), services);
    activate(&plugin).expect("loaded from bytecode");
    command(&plugin, "hello.greet").expect("the command");
    assert_eq!(
        text(&plugin, "w").expect("the text"),
        "Hello, Ada! w documents.not-found"
    );
    assert_eq!(log(&plugin), ["Info: loaded 0.3.0", "Info: greeted Ada 0"]);
}

/// PL-21, PL-16: bytecode that is broken — a byte changed, cut short, not of the engine — is refused or ends in
/// the sandbox; the host lives on and the next plugin works.
#[test]
fn pl21_broken_bytecode_is_refused_and_the_host_lives_on() {
    let host = new_host();
    let bytecode = compile(&host, "hello");
    let mut broken = vec![bytecode[..bytecode.len() / 2].to_vec(), b"JUNK".to_vec()];
    let step = (bytecode.len() / 40).max(1);
    for position in (12..bytecode.len()).step_by(step) {
        let mut changed = bytecode.clone();
        changed[position] ^= 0x5a;
        broken.push(changed);
    }
    let count = broken.len();
    let mut codes = std::collections::BTreeSet::new();
    for bytes in broken {
        let (_test, services) = core();
        let plugin = host.plugin("acme.broken", Code::Bytecode(bytes), services);
        if let Err(error) = activate(&plugin) {
            codes.insert(error.code);
        }
    }
    assert!(
        codes.contains("plugin.broken-bytecode"),
        "{codes:?} of {count}"
    );
    let (_test, plugin) = plugin(&host, "acme.limits", "limits");
    command(&plugin, "limits.count").expect("the host works");
}

/// PL-21, SEC-1: bytecode with the checksum that QuickJS does not check is a forgery: refused before QuickJS
/// reads it.
#[test]
fn pl21_forged_bytecode_with_the_unchecked_checksum_is_refused() {
    let host = new_host();
    let mut bytecode = compile(&host, "hello");
    // The container: magic, format, count, length of the path, the path, length of the module, the module: its
    // version of QuickJS and its checksum.
    let path_length = u32::from_le_bytes(bytecode[12..16].try_into().unwrap()) as usize;
    let module = 16 + path_length + 4;
    bytecode[module + 1..module + 5].copy_from_slice(&[0xff; 4]);
    let (_test, services) = core();
    let plugin = host.plugin("acme.forged", Code::Bytecode(bytecode), services);
    let error = activate(&plugin).expect_err("refused");
    assert_eq!(error.code, "plugin.broken-bytecode", "{error:?}");
    assert!(error.message.contains("checksum"), "{error:?}");
}

/// PL-1, SEC-1: a plugin imports only its own files, by relative paths that stay in its folder, and the module
/// of the services.
#[test]
fn pl1_sec1_imports_stay_inside_the_plugin() {
    let host = new_host();
    for (name, expected) in [
        ("outside", "it goes out of the folder of the plugin"),
        ("bare", "packages are not supported"),
        ("bare-path", "packages are not supported"),
    ] {
        let (_test, plugin) = plugin(&host, "acme.imports", name);
        let error = activate(&plugin).expect_err(name);
        assert!(error.message.contains(expected), "{name}: {error:?}");
        let again = command(&plugin, "run").expect_err("the plugin stays failed");
        assert_eq!(again, error, "{name}");
        assert_eq!(
            plugin.instances(),
            1,
            "{name}: no new instance for a plugin that cannot load"
        );
    }
}

/// PL-16, AG-6: an exception the plugin does not catch ends the call with the place where it was thrown; the
/// stack is in the log of the plugin.
#[test]
fn pl16_an_exception_ends_the_call_with_its_place() {
    let host = new_host();
    let (_test, plugin) = plugin(&host, "acme.exception", "exception");
    let error = command(&plugin, "exception.throw").expect_err("thrown");
    assert_eq!(error.code, "plugin.exception");
    assert_eq!(
        error.message,
        "TypeError: cannot read property 'description' of null"
    );
    assert!(
        error
            .place
            .starts_with("plugin acme.exception, commandHandler.run, lib/fail.js:3:"),
        "{error:?}"
    );
    let exception = plugin.last_exception().expect("the exception");
    assert_eq!(
        (exception.file.as_str(), exception.line),
        ("lib/fail.js", 3)
    );
    assert!(
        exception.stack.contains("main.js:"),
        "the frame of the caller: {exception:?}"
    );
    assert!(
        log(&plugin)[0].starts_with("Error: TypeError: cannot read property"),
        "{:?}",
        log(&plugin)
    );

    let error = command(&plugin, "exception.value").expect_err("a string thrown");
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("plugin.exception", "Uncaught just a string")
    );
    assert_eq!(plugin.instances(), 1);
}
