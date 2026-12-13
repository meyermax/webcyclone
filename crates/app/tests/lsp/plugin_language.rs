//! A language of a third-party plugin with its server in the whole application (PL-11, AR-1,
//! docs/decisions/0077): the editor gives the file the language of the plugin, Comment with Line Comment writes
//! its comment, the application makes the client of the server, the server is a real process of the system —
//! a script of `sh` that says hello and what is wrong with the file, then reads what it is told — and its
//! diagnostic is shown; when the plugin goes, the file is plain text again and the client and its process go.

use std::{cell::RefCell, path::Path, rc::Rc};

use gpui_kit::TestAppContext;
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        Handlers, Host, Plugin,
        errors::ApiError,
        language_servers::{LanguageServer, ProgramPlace, ServerCommand, ServerProgram},
        languages::{Delimiters, Feature, Language},
        manifest::{Manifest, Permissions, StringResource},
    },
};

use crate::window::{Running, built_in};

const CARGO: &str = "Cargo.toml";
const CARGO_TEXT: &str = "[package]\nname =\n";
const CLIENT: &str = "lsp-4-acme-4-toml-5-shell";

/// One message of the protocol with its header, as `printf` writes it.
fn framed(body: &str) -> String {
    format!("Content-Length: {}\\r\\n\\r\\n{body}", body.len())
}

/// A server in `sh`: hello, then the diagnostic of the file, then it reads its input until it is closed.
pub fn script(root: &Path) -> String {
    let hello = r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"textDocumentSync":1},"serverInfo":{"name":"shell","version":"1.0"}}}"#;
    let uri = format!("file://{}/{CARGO}", root.display());
    let diagnostics = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":"{uri}","diagnostics":[{{"range":{{"start":{{"line":1,"character":0}},"end":{{"line":1,"character":4}}}},"severity":1,"message":"Expected a value after `=`","source":"shell"}}]}}}}"#
    );
    format!(
        "printf '{}'; printf '{}'; exec cat > /dev/null",
        framed(hello),
        framed(&diagnostics)
    )
}

/// TOML of a third-party plugin without code, with its server.
pub fn plugin(script: String) -> Plugin {
    let pair = |open: &str, close: &str| Delimiters {
        open: open.into(),
        close: close.into(),
    };
    let language = Language {
        id: "toml".into(),
        name_key: "language".into(),
        extensions: vec!["toml".into()],
        file_names: vec!["Cargo.lock".into()],
        comment: Some("#".into()),
        block_comment: None,
        brackets: vec![pair("[", "]"), pair("{", "}")],
        auto_closing: vec![pair("[", "]"), pair("\"", "\"")],
        grammar: None,
    };
    let server = LanguageServer {
        id: "acme.toml.shell".into(),
        title_key: "server".into(),
        languages: vec!["toml".into()],
        program: ServerProgram::Command(ServerCommand {
            program: "sh".into(),
            place: ProgramPlace::System,
            arguments: vec!["-c".into(), script],
        }),
        initialization: None,
        settings: None,
        features: vec![Feature::Completion],
        completion_triggers: Vec::new(),
        signature_triggers: Vec::new(),
    };
    Plugin {
        manifest: Manifest {
            id: "acme.toml".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![language.into(), server.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"TOML\"\nlanguage = \"TOML\"\nserver = \"Shell\"\n".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: Some(Permissions {
                processes: vec!["sh".into()],
                ..Permissions::default()
            }),
        },
        handlers: Handlers::default(),
    }
}

/// The built-in plugins and the plugin of TOML, as the host of plugins would register it once a person allowed what
/// it asks for: to run `sh` (docs/decisions/0078).
fn with_toml(script: Rc<RefCell<String>>) -> impl FnOnce(&Registry, &Host) -> Vec<ApiError> {
    move |registry, host| {
        let mut errors = built_in(registry, host);
        let plugin = plugin(script.take());
        let (id, asked) = (
            plugin.manifest.id.clone(),
            plugin.manifest.permissions.clone(),
        );
        errors.extend(registry.register(plugin, TrustLevel::ThirdParty).err());
        registry.set_granted(&id, asked.unwrap_or_default());
        errors
    }
}

fn language(running: &Running) -> String {
    let document = running.document(CARGO);
    running.read(|cx| document.read(cx).language().to_owned())
}

#[gpui_kit::test]
fn pl11_ar1_the_application_runs_the_server_of_a_language_of_a_plugin(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(String::new()));
    let written = script.clone();
    let before = move |root: &Path, _: &Path| *written.borrow_mut() = self::script(root);
    let running = Running::start(&[(CARGO, CARGO_TEXT)], before, with_toml(script), cx);
    running.cx.borrow().executor().allow_parking();
    // A third-party plugin runs no program in a project that is not trusted (docs/decisions/0084).
    running.app.trust.set(true);
    assert!(
        running.app.registry.plugin(CLIENT).is_some(),
        "the application made the client"
    );
    running.open_file(CARGO);
    assert_eq!(language(&running), "toml");

    running.wait_until("the server says what is wrong", |running| {
        let published = running.app.services.diagnostics.of(CARGO);
        published
            .iter()
            .any(|published| !published.diagnostics.is_empty())
    });
    let published = running.app.services.diagnostics.of(CARGO);
    assert_eq!(published[0].provider, format!("{CLIENT}.server"));
    assert_eq!(
        published[0].diagnostics[0].message,
        "Expected a value after `=`"
    );
    assert!(
        running.status().contains(&"Shell 1.0".to_owned()),
        "{:?}",
        running.status()
    );

    running.caret_after(CARGO, "[package]");
    running.execute(webcyclone_editor::COMMENT_LINE, Vec::new());
    running.settle();
    assert_eq!(running.text(CARGO), "# [package]\nname =\n");

    running.app.registry.unregister("acme.toml").unwrap();
    running.wait_until("the client goes with the plugin", |running| {
        running.app.registry.plugin(CLIENT).is_none() && language(running) == "plaintext"
    });
    running.wait_until("its diagnostics go", |running| {
        running.app.services.diagnostics.of(CARGO).is_empty()
    });
}

/// The processes that this test started (nextest runs a test in a process of its own), but `ps` that lists them.
fn children() -> Vec<u32> {
    // By its path, not by its name: a name is looked for in every directory of `PATH`, and each directory
    // without the program is a start that fails — for a moment a child of the test with the name of the test,
    // which the list would count (docs/decisions/0123).
    let ps = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid="])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let ps_id = ps.id();
    let listed = ps.wait_with_output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let me = std::process::id();
    let children = listed.lines().filter_map(|line| {
        let mut numbers = line.split_whitespace().map(|number| number.parse::<u32>());
        let (Some(Ok(pid)), Some(Ok(parent))) = (numbers.next(), numbers.next()) else {
            return None;
        };
        (parent == me && pid != ps_id).then_some(pid)
    });
    children.collect()
}

/// PL-11, REL-1: closing the project ends the server of the plugin, a real process.
#[gpui_kit::test]
fn pl11_rel1_closing_the_project_ends_the_server_of_a_plugin(cx: &mut TestAppContext) {
    let script = Rc::new(RefCell::new(String::new()));
    let written = script.clone();
    let before = move |root: &Path, _: &Path| *written.borrow_mut() = self::script(root);
    let running = Running::start(&[(CARGO, CARGO_TEXT)], before, with_toml(script), cx);
    running.cx.borrow().executor().allow_parking();
    // A third-party plugin runs no program in a project that is not trusted (docs/decisions/0084).
    running.app.trust.set(true);
    running.open_file(CARGO);
    running.wait_until("the server runs", |running| {
        let published = running.app.services.diagnostics.of(CARGO);
        published
            .iter()
            .any(|published| !published.diagnostics.is_empty())
    });
    assert_eq!(children().len(), 1, "the server: {:?}", children());
    running.update(webcyclone_app::close_project);
    // The window is gone: no frames any more, only the tasks run.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !children().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the server ends with the project: not in 30 s"
        );
        running.cx.borrow().run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
