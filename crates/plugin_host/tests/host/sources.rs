//! The code of a plugin: its modules, bytecode, exceptions with their places.

use super::*;

fn activate(plugin: &RunningPlugin) -> Result<(), ApiError> {
    block_on(plugin.activate())
}

fn compile(host: &PluginHost, name: &str) -> Vec<u8> {
    let (_test, services) = core();
    block_on(host.compile(
        "acme.compiled",
        services,
        files(name),
        "main.js",
        Vec::new(),
    ))
    .expect("it compiles")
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
    assert_eq!(
        log(&plugin),
        [
            format!("Info: loaded {}", api::VERSION),
            "Info: greeted Ada 0".to_owned()
        ]
    );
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

/// PL-1, SEC-1, AG-6: a plugin imports only its own files, by relative paths that stay in its folder, and the module
/// of the services. A refused `import` is an error of the contract with the place of its specifier.
#[test]
fn pl1_sec1_imports_stay_inside_the_plugin() {
    let host = new_host();
    for (name, code, message, line, character) in [
        (
            "outside",
            "plugin.outside",
            "it goes out of the folder of the plugin",
            0,
            23,
        ),
        (
            "bare",
            "plugin.npm-import",
            "packages are not supported",
            0,
            21,
        ),
        (
            "bare-path",
            "plugin.npm-import",
            "packages are not supported",
            0,
            22,
        ),
        (
            "missing",
            "plugin.missing-file",
            "there is no such file in the plugin",
            1,
            24,
        ),
    ] {
        let (_test, plugin) = plugin(&host, "acme.imports", name);
        let error = activate(&plugin).expect_err(name);
        assert_eq!(error.code, code, "{name}: {error:?}");
        assert!(error.message.contains(message), "{name}: {error:?}");
        let source = error
            .source
            .clone()
            .unwrap_or_else(|| panic!("{name}: the place: {error:?}"));
        assert_eq!(
            (
                source.path.as_str(),
                source.position.line,
                source.position.character
            ),
            ("main.js", line, character),
            "{name}"
        );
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
    // The place of the contract: from zero, the column in UTF-16 units; QuickJS counts from one.
    let source = error.source.clone().expect("the place in the source");
    assert_eq!(
        (source.path.as_str(), source.position.line),
        ("lib/fail.js", 2),
        "{source:?}"
    );
    let exception = plugin.last_exception().expect("the exception");
    assert_eq!(
        source.position.character + 1,
        exception.column,
        "{exception:?}"
    );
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

/// PL-1, docs/decisions/0076: the links of the converter of TypeScript are how the modules find each other —
/// `./lib` is `lib/index.js` — and only they lead elsewhere than the path written; the engine says the methods of
/// the handlers once the plugin is loaded, and its memory is counted (PL-18).
#[test]
fn pl1_the_links_of_the_converter_lead_the_imports_and_the_methods_are_read() {
    let host = new_host();
    let files = vec![
        SourceFile {
            path: "main.js".into(),
            text: "import { greet } from \"./lib\";\nconsole.log(greet());\n\
                   export default { commandHandler: { run() {} }, toolWindowHandler: { text: () => greet() } };\n"
                .into(),
        },
        SourceFile {
            path: "lib/index.js".into(),
            text: "export const greet = () => \"linked\";\n".into(),
        },
    ];
    let (_test, services) = core();
    let unlinked = Code::Source {
        files: files.clone(),
        main: "main.js".into(),
        links: Vec::new(),
    };
    let plugin = host.plugin("acme.unlinked", unlinked, services);
    let error = activate(&plugin).expect_err("`./lib` is not a file");
    assert_eq!(error.code, "plugin.missing-file", "{error}");
    assert_eq!(plugin.methods(), None, "not loaded");

    let (_test, services) = core();
    let linked = Code::Source {
        files,
        main: "main.js".into(),
        links: vec![webcyclone_plugin_host::Link {
            module: "main.js".into(),
            specifier: "./lib".into(),
            target: "lib/index.js".into(),
        }],
    };
    let plugin = host.plugin("acme.linked", linked, services);
    activate(&plugin).expect("linked");
    assert_eq!(log(&plugin), ["Info: linked"]);
    assert_eq!(
        plugin.methods(),
        Some(vec![
            "commandHandler.run".to_owned(),
            "toolWindowHandler.text".to_owned()
        ])
    );
    assert!(plugin.memory_bytes() > 0);
}
