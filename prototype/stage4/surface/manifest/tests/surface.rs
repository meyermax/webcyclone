//! Checks of the probe on real files, the real registry of the core and the WIT files of the contract.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_core::{Registry, TrustLevel, testing};
use webcyclone_plugin_api::{Plugin, VERSION, manifest::Contribution, search::SearchKind};
use webcyclone_stage4_surface_probe::{
    activation::{self, Event, Trigger},
    directories::{self, Places},
    environment,
    permissions::{self, Decision, FileScope, Grant, Grants, Permission, PluginPlace, Requested},
    plugin_toml::{self, Implementation},
    storage::{self, Limits, Store},
};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins")
}

fn example(name: &str) -> plugin_toml::PluginToml {
    plugin_toml::read_folder(&examples().join(name)).unwrap_or_else(|error| panic!("{name}: {error:?}"))
}

fn parse(text: &str) -> Result<plugin_toml::PluginToml, webcyclone_plugin_api::errors::ApiError> {
    plugin_toml::parse(text, Vec::new(), "plugin.toml")
}

#[test]
fn pl2_the_three_examples_of_the_specification_parse() {
    let hello = example("hello");
    assert_eq!(hello.manifest.id, "acme.hello");
    assert_eq!(hello.implementation, Some(Implementation::Ts));
    assert_eq!(hello.main.as_deref(), Some("src/main.ts"));
    assert!(hello.permissions.0.is_empty());
    assert_eq!(hello.manifest.contributions.len(), 3);
    assert_eq!(hello.manifest.strings.len(), 1);

    let todo = example("todo");
    assert_eq!(todo.permissions.0, BTreeSet::from([Permission::ReadFiles(FileScope::Project)]));
    let window = todo.manifest.contributions.iter().find_map(|c| match c {
        Contribution::ToolWindow(window) => Some(window),
        _ => None,
    });
    let window = window.expect("a tool window");
    assert_eq!(window.actions.len(), 1);
    assert!(matches!(window.content, webcyclone_plugin_api::tool_windows::ContentKind::List));

    let checks = example("no-console");
    assert_eq!(
        checks.permissions.0,
        BTreeSet::from([Permission::ReadFiles(FileScope::Project), Permission::WriteFiles(FileScope::Project)])
    );
    let locales: Vec<_> = checks.manifest.strings.iter().map(|s| s.locale.as_str()).collect();
    assert_eq!(locales, ["en", "ru"]);
    let lines: Vec<_> = checks.places.iter().map(|place| (place.case, place.line)).collect();
    assert_eq!(lines, [("document-listener", 16), ("language-provider", 22), ("setting", 27)]);
}

/// The record that `plugin.toml` gives is the one the registry takes. The examples are written for 0.4.0;
/// the core is 0.3.0, so the test gives them its version.
fn registered(name: &str, trust: TrustLevel) -> Result<(), webcyclone_plugin_api::errors::ApiError> {
    let mut manifest = example(name).manifest;
    manifest.api_version = VERSION.into();
    let handlers = testing::handlers(|_| std::future::ready(Ok(())));
    Registry::new().register(Plugin { manifest, handlers }, trust).map(|_| ())
}

#[test]
fn pl2_the_examples_register_in_the_registry_of_the_core() {
    registered("hello", TrustLevel::ThirdParty).unwrap();
    registered("todo", TrustLevel::ThirdParty).unwrap();
    // The language provider is for built-in plugins only in 0.3: 0.4.0 has to open a part of it (the station
    // "languages" decides which).
    let refused = registered("no-console", TrustLevel::ThirdParty).unwrap_err();
    assert_eq!(refused.code, "contribution.trust", "{refused:?}");
    registered("no-console", TrustLevel::BuiltIn).unwrap();
}

#[test]
fn ag6_an_error_of_the_registry_points_at_its_line() {
    let text = "id = \"acme.hello\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.3.0\"\n\n[[command]]\nid = \"other.greet\"\ntitle-key = \"name\"\n";
    let mut plugin = parse(text).unwrap();
    plugin.manifest.strings.push(webcyclone_plugin_api::manifest::StringResource { locale: "en".into(), toml: "name = \"Hello\"".into() });
    let handlers = testing::handlers(|_| std::future::ready(Ok(())));
    let error = Registry::new()
        .register(Plugin { manifest: plugin.manifest.clone(), handlers }, TrustLevel::ThirdParty)
        .unwrap_err();
    assert_eq!(error.code, "contribution.foreign-id");
    assert_eq!(plugin.line_of(&error), Some(6), "{error:?}");
}

#[test]
fn ag6_an_error_of_plugin_toml_has_a_code_and_a_line() {
    let head = "id = \"acme.a\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n";
    let cases: &[(&str, &str, &str)] = &[
        ("[[command]]\nid = \"acme.a.b\"\ntitel-key = \"x\"\n", "manifest.unknown-key", "line 7"),
        ("[[command]]\nid = \"acme.a.b\"\n", "manifest.missing-key", "line 5"),
        ("[[status-item]]\nid = \"acme.a.s\"\nside = \"left\"\norder = \"first\"\n", "manifest.wrong-type", "line 8"),
        ("[[tool-window]]\nid = \"acme.a.w\"\ntitle-key = \"t\"\nlocation = \"top\"\ntoggle-command = \"acme.a.t\"\ncontent = \"list\"\n", "manifest.unknown-value", "line 8"),
        ("[[tool-window]]\nid = \"acme.a.w\"\ntitle-key = \"t\"\nlocation = \"left\"\ntoggle-command = \"acme.a.t\"\ncontent = { native = {} }\n", "manifest.unknown-value", "line 10"),
        ("[[command]\n", "manifest.syntax", "line 5"),
        ("[permissions]\nfiles = { read = [\"../up\"] }\n", "permissions.invalid-path", "line 5"),
        ("[permissions]\nnetwork = [\"https://registry.npmjs.org\"]\n", "permissions.invalid-host", "line 5"),
        ("[permissions]\nclipboard = [\"copy\"]\n", "manifest.unknown-value", "line 6"),
        ("[permissions]\nfile = { read = [\"project\"] }\n", "manifest.unknown-key", "line 6"),
        ("[[setting]]\nkey = \"acme.a.n\"\nkind = \"integer\"\ndefault = \"ten\"\ndescription-key = \"d\"\n", "manifest.wrong-type", "line 5"),
    ];
    for (tail, code, line) in cases {
        let error = parse(&format!("{head}{tail}")).expect_err(tail);
        assert_eq!(&error.code, code, "{tail}: {error:?}");
        assert!(error.place.contains(line), "{tail}: {error:?}");
        assert!(!error.expected.is_empty() && !error.fix.is_empty(), "{error:?}");
    }
    let tops: &[(&str, &str, &str)] = &[
        ("implementation = \"rust\"\n", "manifest.unsupported-implementation", "line 5"),
        ("implementation = \"js\"\n", "manifest.unknown-value", "line 5"),
        ("main = \"src/main.ts\"\n", "manifest.main-without-implementation", "line 5"),
        ("implementation = \"ts\"\nmain = \"../main.ts\"\n", "manifest.invalid-path", "line 6"),
        ("implementation = \"ts\"\nactivation = [\"startup\"]\n", "manifest.invalid-activation", "line 6"),
        ("activation = [\"language:css\"]\n", "manifest.activation-without-implementation", "line 5"),
    ];
    for (top, code, line) in tops {
        let error = parse(&format!("{head}{top}")).expect_err(top);
        assert_eq!(&error.code, code, "{top}: {error:?}");
        assert!(error.place.contains(line), "{top}: {error:?}");
    }
}

#[test]
fn pl3_what_wakes_a_plugin_follows_from_its_contributions() {
    let hello = activation::triggers(&example("hello"));
    assert_eq!(hello, [Trigger::Command("acme.hello.greet".into())]);
    let todo = activation::triggers(&example("todo"));
    assert_eq!(
        todo,
        [
            Trigger::Command("acme.todo.toggle".into()),
            Trigger::Command("acme.todo.refresh".into()),
            Trigger::ToolWindow("acme.todo.list".into()),
        ]
    );
    assert!(activation::wakes(&todo, &Event::ToolWindowShown("acme.todo.list")));
    assert!(!activation::wakes(&todo, &Event::FilesChanged), "a project listener does not wake");
    assert!(!activation::wakes(&todo, &Event::SettingChanged("acme.todo.pattern")), "nor a setting");
    let no_files = |_: &str| false;
    assert!(!activation::wakes(&todo, &Event::StartOver { has_file: &no_files }), "nothing at the start");

    let checks = activation::triggers(&example("no-console"));
    assert!(activation::wakes(&checks, &Event::DocumentOpened { language: "typescriptreact" }));
    assert!(!activation::wakes(&checks, &Event::DocumentOpened { language: "css" }));
    assert!(!activation::wakes(&checks, &Event::CommandRun("acme.hello.greet")));

    let head = "id = \"acme.a\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n";
    let named = parse(&format!("{head}implementation = \"ts\"\nactivation = [\"project-file:package.json\", \"after-start\"]\n[[search-source]]\nid = \"acme.a.s\"\nkind = \"symbols\"\n")).unwrap();
    let named = activation::triggers(&named);
    assert!(activation::wakes(&named, &Event::Search(SearchKind::Symbols)));
    let has_package = |path: &str| path == "package.json";
    assert!(activation::wakes(&named, &Event::StartOver { has_file: &has_package }));
    // Themes and key bindings only: no code, nothing wakes it.
    let data_only = parse(&format!("{head}[[key-binding]]\ncommand = \"ui.find-action\"\nkeys = \"cmd-k\"\n")).unwrap();
    assert!(activation::triggers(&data_only).is_empty());
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn pl20_sec2_pl19_the_host_takes_global_plugins_and_the_ones_of_a_trusted_project() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let project = dir.path().join("project");
    let global = config.join(directories::PLUGINS);
    copy_folder(&examples().join("hello"), &global.join("acme.hello"));
    copy_folder(&examples().join("todo"), &global.join("acme.todo"));
    copy_folder(&examples().join("hello"), &global.join("hello"));
    fs::create_dir_all(global.join(".hidden")).unwrap();
    let local = project.join(directories::PROJECT_PLUGINS);
    copy_folder(&examples().join("hello"), &local.join("acme.hello"));
    copy_folder(&examples().join("no-console"), &local.join("acme.no-console"));

    let ids = |discovery: &directories::Discovery| -> Vec<String> {
        discovery.found.iter().map(|found| found.plugin.manifest.id.clone()).collect()
    };
    let codes = |discovery: &directories::Discovery| -> Vec<String> {
        discovery.left.iter().map(|left| left.why.code.clone()).collect()
    };
    let untrusted = directories::discover(&Places { config_dir: Some(&config), project: Some((&project, false)), safe_mode: false });
    assert_eq!(ids(&untrusted), ["acme.hello", "acme.todo"]);
    assert_eq!(codes(&untrusted), ["plugin.folder-mismatch", "plugin.untrusted-project", "plugin.untrusted-project"]);

    let trusted = directories::discover(&Places { config_dir: Some(&config), project: Some((&project, true)), safe_mode: false });
    assert_eq!(ids(&trusted), ["acme.hello", "acme.todo", "acme.no-console"]);
    assert_eq!(codes(&trusted), ["plugin.folder-mismatch", "plugin.duplicate"]);
    assert_eq!(trusted.found[2].place, PluginPlace::Project(project.display().to_string()));
    assert!(!trusted.found[0].frozen);

    let safe = directories::discover(&Places { config_dir: Some(&config), project: Some((&project, true)), safe_mode: true });
    assert!(ids(&safe).is_empty());
    assert!(codes(&safe).iter().all(|code| code == "plugin.safe-mode"), "{:?}", codes(&safe));

    for (id, code) in [("git.extra", "plugin.reserved-id"), ("hello", "plugin.short-id"), ("ui.window", "plugin.reserved-id")] {
        assert_eq!(directories::check_id(id).unwrap_err().code, code);
    }
    directories::check_id("acme.git").unwrap();
}

#[test]
fn pl14_pl15_a_person_answers_once_and_for_each_extension() {
    let todo = example("todo").permissions;
    let mut wider = todo.clone();
    wider.0.insert(Permission::Network("registry.npmjs.org".into()));
    assert_ne!(todo.fingerprint(), wider.fingerprint());
    let same: Requested = Requested(todo.0.iter().cloned().rev().collect());
    assert_eq!(todo.fingerprint(), same.fingerprint(), "the order does not matter");

    match permissions::decide(None, &todo) {
        Decision::Ask { new, first: true, meanwhile } => {
            assert_eq!(new, todo.0);
            assert!(meanwhile.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(permissions::decide(None, &Requested::default()), Decision::Run(BTreeSet::new()));
    let grant = Grant { id: "acme.todo".into(), place: PluginPlace::Global, granted: todo.0.clone(), refused: None };
    assert_eq!(permissions::decide(Some(&grant), &todo), Decision::Run(todo.0.clone()));
    // Asking for less is not a question; it runs with what it asks for now.
    assert_eq!(permissions::decide(Some(&grant), &Requested::default()), Decision::Run(BTreeSet::new()));
    match permissions::decide(Some(&grant), &wider) {
        Decision::Ask { new, first: false, meanwhile } => {
            assert_eq!(new, BTreeSet::from([Permission::Network("registry.npmjs.org".into())]));
            assert_eq!(meanwhile, todo.0);
        }
        other => panic!("{other:?}"),
    }
    let refused = Grant { refused: Some(wider.fingerprint()), ..grant.clone() };
    assert_eq!(permissions::decide(Some(&refused), &wider), Decision::Refused);
    let mut widest = wider.clone();
    widest.0.insert(Permission::Secrets);
    assert!(matches!(permissions::decide(Some(&refused), &widest), Decision::Ask { .. }), "a new request is asked");
    assert!(Permission::Process("node".into()).is_dangerous());
    assert!(!Permission::Process("eslint".into()).is_dangerous());
}

#[test]
fn pl15_the_grants_are_kept_outside_of_the_plugin_and_no_writer_loses_one() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("data/plugin-permissions.toml");
    let writers: Vec<_> = (0..6)
        .map(|writer| {
            let file = file.clone();
            std::thread::spawn(move || {
                let grants = Grants { file };
                for n in 0..5 {
                    let granted = BTreeSet::from([
                        Permission::ReadFiles(FileScope::Project),
                        Permission::ReadFiles(FileScope::Path("~/notes".into())),
                        Permission::Process("eslint".into()),
                        Permission::Command("git.fetch".into()),
                    ]);
                    let place = PluginPlace::Project(format!("/work/проект {writer}"));
                    grants.put(Grant { id: format!("acme.p{n}"), place, granted, refused: None }).unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let read = Grants { file: file.clone() }.read().unwrap();
    assert_eq!(read.len(), 30);
    assert!(read.iter().all(|grant| grant.granted.len() == 4), "{read:?}");
    let names: Vec<_> = fs::read_dir(file.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names.len(), 2, "the file and its lock, no partial file: {names:?}");
}

#[cfg(unix)]
#[test]
fn pl14_a_file_is_checked_by_its_real_path() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let real = fs::canonicalize(dir.path()).unwrap();
    let root = real.join("project");
    let outside = real.join("outside");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(root.join("src/a.ts"), "a").unwrap();
    fs::write(outside.join("secret.txt"), "s").unwrap();
    symlink(outside.join("secret.txt"), root.join("src/link.txt")).unwrap();
    symlink(&outside, root.join("out")).unwrap();
    symlink(root.join("src/a.ts"), root.join("inner-link.ts")).unwrap();
    // The project opened through a link to its root.
    symlink(&root, real.join("project-link")).unwrap();
    let home = real.join("home");
    fs::create_dir_all(home.join("notes")).unwrap();
    fs::write(home.join("notes/n.md"), "n").unwrap();

    let read = BTreeSet::from([Permission::ReadFiles(FileScope::Project), Permission::ReadFiles(FileScope::Path("~/notes".into()))]);
    let check = |path: PathBuf, write: bool, allowed: &BTreeSet<Permission>| {
        permissions::check_file(&path, write, allowed, &root, &home).map_err(|error| error.code)
    };
    assert!(check(root.join("src/a.ts"), false, &read).is_ok());
    assert!(check(real.join("project-link/src/a.ts"), false, &read).is_ok(), "through a link to the root");
    assert!(check(root.join("inner-link.ts"), false, &read).is_ok(), "a link that stays inside");
    assert_eq!(check(root.join("src/link.txt"), false, &read), Err("permissions.not-granted".into()), "a link that leads out");
    assert_eq!(check(root.join("out/secret.txt"), false, &read), Err("permissions.not-granted".into()), "a linked directory");
    assert_eq!(check(root.join("src/../../outside/secret.txt"), false, &read), Err("permissions.unknown-file".into()));
    assert_eq!(check(outside.join("secret.txt"), false, &read), Err("permissions.not-granted".into()));
    assert!(check(home.join("notes/n.md"), false, &read).is_ok(), "a named place");
    assert_eq!(check(root.join("src/a.ts"), true, &read), Err("permissions.not-granted".into()), "read is not write");
    let write = BTreeSet::from([Permission::WriteFiles(FileScope::Project)]);
    assert!(check(root.join("src/new.ts"), true, &write).is_ok(), "a new file in the project");
    assert_eq!(check(root.join("out/new.txt"), true, &write), Err("permissions.not-granted".into()), "a new file behind a link");
    assert!(check(root.join("src/a.ts"), false, &write).is_ok(), "write covers read");
}

/// Every function of every interface the world imports has a rule, and every rule of a present interface
/// names a function that is there.
#[test]
fn pl14_every_function_of_the_world_has_a_rule() {
    let wit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../crates/plugin_api/wit");
    let world = fs::read_to_string(wit.join("world.wit")).unwrap();
    let imported: Vec<&str> = world
        .lines()
        .filter_map(|line| line.trim().strip_prefix("import ")?.strip_suffix(';'))
        .collect();
    let mut functions = BTreeSet::new();
    for entry in fs::read_dir(&wit).unwrap().flatten() {
        let text = fs::read_to_string(entry.path()).unwrap();
        let mut interface = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(name) = line.strip_prefix("interface ").and_then(|rest| rest.strip_suffix(" {")) {
                interface = imported.contains(&name).then_some(name.to_owned());
            }
            if let (Some(interface), Some((name, rest))) = (&interface, line.split_once(": ")) {
                if rest.starts_with("func(") || rest.starts_with("async func(") {
                    functions.insert(format!("{interface}.{}", name.trim_start_matches('%')));
                }
            }
        }
    }
    let rules: BTreeSet<String> = permissions::RULES.iter().map(|(name, _)| (*name).to_owned()).collect();
    let missing: Vec<_> = functions.difference(&rules).collect();
    assert!(missing.is_empty(), "functions without a rule: {missing:?}");
    let new = ["storage", "clipboard", "secrets", "leaving", "dialogs.confirm"];
    let unknown: Vec<_> = rules
        .difference(&functions)
        .filter(|rule| !new.iter().any(|new| rule.starts_with(new)))
        .collect();
    assert!(unknown.is_empty(), "rules of functions that are not in the WIT: {unknown:?}");
    assert_eq!(functions.len(), 45, "{functions:?}");
}

#[test]
fn pl13_the_data_store_keeps_values_within_limits_and_writes_whole() {
    let dir = tempfile::tempdir().unwrap();
    let file = storage::file_of(dir.path(), "acme.todo", Some(Path::new("/work/проект")));
    assert!(file.starts_with(dir.path().join("plugin-data/acme.todo/projects")));
    assert_ne!(file, storage::file_of(dir.path(), "acme.todo", Some(Path::new("/work/other"))));
    let limits = Limits { key: 8, value: 16, total: 40 };
    let mut store = Store::open(file.clone(), Some(Path::new("/work/проект")), limits).unwrap();
    assert_eq!(store.save().unwrap(), false, "nothing to write");
    store.set("mode", Some("split".into())).unwrap();
    store.set("mode.b", Some("{\"a\":1}".into())).unwrap();
    store.set("other", Some("x".into())).unwrap();
    assert_eq!(store.get("mode"), Some("split"));
    assert_eq!(store.keys("mode"), ["mode", "mode.b"]);
    assert_eq!(store.set("a-very-long-key", Some("x".into())).unwrap_err().code, "storage.invalid-key");
    assert_eq!(store.set("big", Some("x".repeat(17))).unwrap_err().code, "storage.too-big");
    store.set("k1", Some("x".repeat(10))).unwrap();
    assert_eq!(store.set("k2", Some("x".repeat(10))).unwrap_err().code, "storage.too-big", "the whole store");
    store.set("other", None).unwrap();
    store.set("mode", None).unwrap();
    store.set("k2", Some("x".repeat(10))).unwrap();
    assert!(store.save().unwrap());
    let again = Store::open(file.clone(), None, limits).unwrap();
    assert_eq!(again.get("mode.b"), Some("{\"a\":1}"));
    assert_eq!(again.get("other"), None);
    assert_eq!(again.get("mode"), None);
    assert_eq!(again.size(), store.size());
    let names: Vec<_> = fs::read_dir(file.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names.len(), 1, "no partial file is left: {names:?}");
    fs::write(&file, "{ not json").unwrap();
    assert_eq!(Store::open(file, None, limits).err().map(|e| e.code), Some("storage.unreadable".into()));
}

#[cfg(unix)]
#[test]
fn pl12_a_process_of_a_third_party_plugin_gets_a_clean_environment() {
    let application = [
        ("PATH", "/usr/bin:/bin"),
        ("HOME", "/Users/someone"),
        ("GITHUB_TOKEN", "ghp_secret"),
        ("NPM_TOKEN", "npm_secret"),
        ("GIT_DIR", "/elsewhere/.git"),
        ("LANG", "en_US.UTF-8"),
    ]
    .map(|(name, value)| (name.into(), value.into()));
    let changes = [("NODE_ENV".to_owned(), Some("production".to_owned())), ("LANG".to_owned(), None)];
    let clean = environment::clean(application, &changes);
    let output = environment::command("/usr/bin/env", &clean).output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort();
    assert_eq!(lines, ["HOME=/Users/someone", "NODE_ENV=production", "PATH=/usr/bin:/bin"]);
    let _ = Arc::new(());
}
