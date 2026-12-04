//! The samples of the contract 0.4.0 against the core: third-party plugins that register, what is there now,
//! and the services of step 6 (docs/decisions/0070, "Что оставлено шагам 3–12"; 0073).

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use gpui_kit::TestAppContext;
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Host,
        commands::Argument,
        errors::ApiError,
        manifest::{ActivationEvent, Implementation},
        storage::{Storage, Store},
        text::{Position, Range},
        texts::Label,
        tool_windows::{CheckChange, FieldKind, TableCell, TableSort, TextField, ToolWindowEvent},
    },
    testing::{TestHost, wait},
};

use crate::{gpui_runtime::GpuiRuntime, stage4};

fn items() -> Vec<stage4::Item> {
    let item = |id: &str, file: &str, line, text: &str| stage4::Item {
        id: id.into(),
        file: file.into(),
        line,
        text: text.into(),
        done: false,
    };
    vec![
        item("1", "src/a.ts", 12, "TODO: split"),
        item("2", "src/b.ts", 3, "FIXME: the limit"),
        item("3", "README.md", 40, "TODO: a picture"),
    ]
}

/// The three samples, as the host of plugins registers them: third-party.
fn host(cx: &mut TestAppContext) -> TestHost {
    let host = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
    let registry = &host.registry;
    for plugin in [
        stage4::todo(host.host(), items()),
        stage4::toml(host.host()),
        stage4::no_console(host.host()),
    ] {
        registry
            .register(plugin, TrustLevel::ThirdParty)
            .unwrap_or_else(|error| panic!("{error}"));
    }
    host
}

/// Runs the tasks until the future has ended.
fn ended<T: Send + 'static>(
    future: impl Future<Output = T> + Send + 'static,
    cx: &mut TestAppContext,
) -> T {
    let result = Arc::new(Mutex::new(None));
    let sent = result.clone();
    let task = cx.executor().spawn(async move {
        *sent.lock().unwrap() = Some(future.await);
    });
    cx.run_until_parked();
    drop(task);
    let result = result.lock().unwrap().take();
    result.expect("the future ended")
}

fn run(
    host: &TestHost,
    command: &str,
    args: Vec<Argument>,
    cx: &mut TestAppContext,
) -> Result<(), ApiError> {
    let call = host.calls.run_command(command, args).unwrap();
    ended(call, cx)
}

/// A store in memory: the one of the core comes with step 6.
#[derive(Default)]
struct Remembered(Mutex<BTreeMap<String, String>>);

impl Storage for Remembered {
    fn get(&self, _store: Store, key: String) -> Result<Option<String>, ApiError> {
        Ok(self.0.lock().unwrap().get(&key).cloned())
    }

    fn keys(&self, _store: Store, prefix: String) -> Result<Vec<String>, ApiError> {
        let values = self.0.lock().unwrap();
        let keys = values.keys().filter(|key| key.starts_with(&prefix));
        Ok(keys.cloned().collect())
    }

    fn set(&self, _store: Store, key: String, value: Option<String>) -> Result<(), ApiError> {
        let mut values = self.0.lock().unwrap();
        match value {
            Some(value) => values.insert(key, value),
            None => values.remove(&key),
        };
        Ok(())
    }

    fn flush(&self, _store: Store) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

/// PL-2, PL-14, AR-5: the samples are third-party plugins as `plugin.toml` describes them; a built-in one
/// names no code.
#[gpui_kit::test]
fn pl2_pl14_the_samples_of_0_4_are_third_party_plugins(cx: &mut TestAppContext) {
    let host = host(cx);
    let todo = host.registry.plugin("acme.todo").unwrap();
    let code = todo.code.unwrap();
    assert_eq!(code.implementation, Implementation::Ts);
    assert_eq!(code.main, "src/main.ts");
    assert_eq!(
        code.activation,
        [ActivationEvent::ProjectFile("package.json".into())]
    );
    assert!(todo.permissions.secrets);
    let toml = host.registry.plugin("acme.toml").unwrap();
    assert_eq!(toml.code, None, "a language and a server, no code");
    assert_eq!(toml.permissions.processes, ["taplo"]);
    assert!(
        host.registry
            .plugin("acme.no-console")
            .unwrap()
            .code
            .is_some()
    );

    let other = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
    let error = other
        .registry
        .register(stage4::todo(other.host(), Vec::new()), TrustLevel::BuiltIn)
        .unwrap_err();
    assert_eq!(error.code, "manifest.built-in-fields", "{error}");
}

/// PL-13, PL-14, PL-9, question 51 of 0050: the sample of 0.4 with the services of the core (step 6,
/// docs/decisions/0073): its own store, the clipboard through the main thread, the confirmation of the core,
/// its own secrets and its mark before leaving.
#[gpui_kit::test]
fn pl13_pl14_pl9_the_sample_uses_the_services_of_the_core(cx: &mut TestAppContext) {
    use webcyclone_core::{
        DataStores, LeavingMarks, StorageService, api::secrets::Secrets as _,
        testing::secrets_in_memory,
    };
    const TODO_ID: &str = "acme.todo";

    let runtime: Arc<dyn webcyclone_core::Runtime> = Arc::new(GpuiRuntime(cx.executor()));
    let test = TestHost::new(runtime.clone());
    let stores = DataStores::new(None, Arc::new(|_| {}), runtime.clone());
    let storage = StorageService::new(stores, test.paths.clone()).of(TODO_ID);
    let (clipboard, requests) = webcyclone_core::clipboard();
    cx.update(|cx| webcyclone_ui::serve_clipboard(requests, cx));
    let secrets = secrets_in_memory();
    let leaving = LeavingMarks::new(test.registry.clone());
    let host = Host {
        storage: Arc::new(storage),
        clipboard: Arc::new(clipboard),
        secrets: Arc::new(secrets.of(TODO_ID, runtime.clone())),
        leaving: Arc::new(leaving.of(TODO_ID)),
        ..test.host()
    };
    let todo = stage4::todo(host.clone(), items());
    test.registry
        .register(todo, TrustLevel::ThirdParty)
        .unwrap();
    cx.run_until_parked();

    run(
        &test,
        stage4::APPLY,
        vec![Argument::new("pattern", "FIXME")],
        cx,
    )
    .unwrap();
    let kept = host.storage.get(Store::Project, "pattern".into()).unwrap();
    assert_eq!(kept.as_deref(), Some("FIXME"), "its store of the project");
    assert_eq!(
        host.storage.get(Store::Global, "pattern".into()).unwrap(),
        None
    );

    run(&test, stage4::COPY, vec![Argument::new("element", "1")], cx).unwrap();
    let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("src/a.ts:12 TODO: split"));

    test.take_log();
    run(&test, stage4::FORGET, Vec::new(), cx).unwrap();
    assert_eq!(
        test.take_log(),
        ["confirm acme.todo.forget-question count=0 -> acme.todo.forget-done"]
    );

    let with_token = secrets.of(TODO_ID, runtime);
    ended(
        async move { with_token.set("token".into(), "s3cr3t".into()).await },
        cx,
    )
    .unwrap();
    run(&test, stage4::SYNC, Vec::new(), cx).unwrap();
    assert!(
        leaving.is_empty(),
        "the mark is taken away when the sync is over"
    );
}

/// PL-9: a table gives its rows in pages in the order the user chose, a form its fields with their values;
/// the button of the form keeps the value in the store, a check box changes the row.
#[gpui_kit::test]
fn pl9_a_table_gives_its_rows_in_pages_and_a_form_its_fields(cx: &mut TestAppContext) {
    let test = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
    let host = Host {
        storage: Arc::new(Remembered::default()),
        ..test.host()
    };
    let plugin = stage4::todo(host, items());
    let windows = plugin.handlers.tool_window_handler.clone().unwrap();
    let commands = plugin.handlers.command_handler.clone().unwrap();
    test.registry
        .register(plugin, TrustLevel::ThirdParty)
        .unwrap();

    let by_line = TableSort {
        by: "line".into(),
        descending: true,
    };
    let page = wait(windows.table_rows(stage4::LIST.into(), Some(by_line.clone()), 1, 1));
    let page = page.unwrap();
    assert_eq!((page.total, page.first), (3, 1));
    let ids: Vec<_> = page.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["1"], "40, 12, 3: the second one");
    assert_eq!(page.rows[0].cells[2], TableCell::Number(12.0));
    assert_eq!(
        page.rows[0].cells[1],
        TableCell::Label(Label::Data("src/a.ts".into()))
    );

    let checked = ToolWindowEvent::Checked(CheckChange {
        element: "1".into(),
        cell: Some("done".into()),
        checked: true,
    });
    wait(windows.event(stage4::LIST.into(), checked)).unwrap();
    let page = wait(windows.table_rows(stage4::LIST.into(), Some(by_line), 1, 1)).unwrap();
    assert_eq!(page.rows[0].cells[0], TableCell::Check(true));

    let form = wait(windows.form(stage4::FILTER.into())).unwrap();
    let ids: Vec<_> = form.fields.iter().map(|field| field.id.as_str()).collect();
    assert_eq!(ids, ["pattern", "limit", "done", "severity"]);
    assert_eq!(form.submit.command, stage4::APPLY);
    let pattern =
        |form: &webcyclone_core::api::tool_windows::FormContent| match &form.fields[0].kind {
            FieldKind::Text(TextField { value, .. }) => value.clone(),
            other => panic!("{other:?}"),
        };
    assert_eq!(pattern(&form), "TODO|FIXME");
    let apply = vec![Argument::new("pattern", "FIXME")];
    wait(commands.run(stage4::APPLY.into(), apply)).unwrap();
    assert_eq!(test.take_log(), [format!("refresh {}", stage4::LIST)]);
    let form = wait(windows.form(stage4::FILTER.into())).unwrap();
    assert_eq!(pattern(&form), "FIXME", "kept in the store");
}

/// PL-11: the language of a plugin is the one of its files, also for a plugin that asks the service.
#[gpui_kit::test]
fn pl11_the_language_of_a_plugin_is_the_one_of_its_files(cx: &mut TestAppContext) {
    let host = host(cx);
    let documents = host.host().documents;
    for (path, language) in [
        ("Cargo.toml", "toml"),
        ("Cargo.lock", "toml"),
        ("src/main.ts", "typescript"),
        ("Makefile", "plaintext"),
    ] {
        assert_eq!(documents.language_of(path.into()), language, "{path}");
    }
    host.registry.unregister("acme.toml").unwrap();
    assert_eq!(documents.language_of("Cargo.toml".into()), "plaintext");
}

/// PL-8, PL-6: a third-party plugin publishes diagnostics of any file and gives their quick fix; the core
/// asks it as a provider of every language; the core keeps its decorations (step 8); it hears where the user
/// is.
#[gpui_kit::test]
fn pl8_pl6_a_third_party_plugin_diagnoses_and_fixes_any_file(cx: &mut TestAppContext) {
    let host = host(cx);
    host.documents
        .add_file("src/a.ts", "let a = 1;\nconsole.log(a);\n");
    let document = host.documents.open("src/a.ts");
    cx.run_until_parked();
    let published = host.services.diagnostics.of("src/a.ts");
    assert_eq!(published.len(), 1, "{published:?}");
    assert_eq!(published[0].provider, stage4::CHECKS);
    let [found] = &published[0].diagnostics[..] else {
        panic!("{published:?}");
    };
    assert_eq!(found.code.as_deref(), Some("no-console"));
    assert_eq!(found.range.start, Position::new(1, 0));
    // The decorations are kept for the version of the document; the plugin made no error.
    let marked = host.services.decorations.of("src/a.ts");
    assert_eq!(marked.len(), 1, "{marked:?}");
    assert_eq!(
        (marked[0].source.as_str(), marked[0].version),
        (stage4::MARKS, Some(document.version))
    );
    assert_eq!(marked[0].decorations[0].range, found.range);
    let stats = host.registry.stats("acme.no-console").unwrap();
    assert_eq!(stats.last_error, None);

    let whole = Range::new(Position::new(0, 0), Position::new(2, 0));
    let actions = host.calls.code_actions(&document, whole, None).unwrap();
    let actions = ended(actions, cx).unwrap();
    let [fix] = &actions[..] else {
        panic!("{actions:?}");
    };
    assert_eq!(fix.provider, stage4::CHECKS);
    assert_eq!(fix.value.title, "Remove console.log");
    let edits = host
        .calls
        .resolve_code_action(&fix.provider, &document, &fix.value.data)
        .unwrap();
    let edits = ended(edits, cx).unwrap();
    let removed = Range::new(Position::new(1, 0), Position::new(2, 0));
    assert_eq!(edits[0].edits[0].range, removed);

    host.documents
        .select(Range::new(Position::new(1, 4), Position::new(1, 4)));
    cx.run_until_parked();
    let items = host.services.status_items.items("en");
    let caret = items.iter().find(|item| item.id == stage4::CARET).unwrap();
    assert_eq!(caret.text, "Ln 2, Col 5");
}
