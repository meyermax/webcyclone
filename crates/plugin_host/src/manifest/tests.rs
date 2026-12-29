use std::{path::PathBuf, sync::Arc};

use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        Plugin,
        manifest::{ActivationEvent, ClipboardAccess, Contribution, FileScope, Implementation},
        values::Value as SettingValue,
    },
    testing::{TestHost, ThreadRuntime},
};

use super::*;
use crate::{Code, Limits, PluginHost, Settings};

/// The three examples of the guide, test data of the host.
fn folder(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/folders")
        .join(name)
}

/// A minimal manifest with `rest` after it.
fn text(rest: &str) -> String {
    format!(
        "id = \"acme.test\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n{rest}"
    )
}

/// The code, where the error is (line and column from one), and the message.
fn error_of(text: &str) -> (String, String, String) {
    let error = parse(text, "acme.test").expect_err(text);
    let source = error
        .source
        .clone()
        .expect("an error of the file has its place");
    (error.code, source.to_string(), error.message)
}

/// The handlers of a plugin of the host: nothing of it runs while it is only registered.
fn registered(registry: &Registry, manifest: Manifest) -> Result<(), ApiError> {
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let host = PluginHost::new(Settings {
        cache: None,
        threads: 1,
        limits: Limits::default(),
    });
    let code = Code::Source {
        files: Vec::new(),
        main: DEFAULT_MAIN.to_owned(),
        links: Vec::new(),
    };
    // Nothing of it runs: it may do nothing.
    let caller = crate::permissions::Caller::nobody(&manifest.id);
    let running = host.plugin(&manifest.id, code, test.host(), caller);
    let plugin = Plugin {
        manifest,
        handlers: running.handlers(),
    };
    registry.register(plugin, TrustLevel::ThirdParty).map(drop)
}

/// PL-2: the three plugins of the specification as the guide writes them are read into the record `manifest`
/// with their texts, the contributions in the order of the file, and the registry of the core takes them as
/// third-party plugins.
#[test]
fn pl2_the_three_examples_of_the_guide_are_read_and_registered() {
    let registry = Registry::new();
    for (name, contributions) in [
        ("acme.hello", vec!["command", "key binding", "notification"]),
        (
            "acme.todo",
            vec![
                "command",
                "command",
                "tool window",
                "project listener",
                "setting",
            ],
        ),
        (
            "acme.no-console",
            vec!["document listener", "language provider", "setting"],
        ),
    ] {
        let read = read_folder(&folder(name), name).unwrap_or_else(|error| panic!("{error}"));
        let manifest = &read.manifest;
        assert_eq!(manifest.id, name);
        assert_eq!(manifest.implementation, Some(Implementation::Ts));
        assert_eq!(manifest.main.as_deref(), Some("src/main.ts"));
        let kinds: Vec<String> = manifest
            .contributions
            .iter()
            .map(|contribution| {
                let place = contribution_place(name, contribution);
                let what = place.split(", ").nth(1).unwrap_or_default().to_owned();
                let words: Vec<&str> = what.split(' ').collect();
                match words.as_slice() {
                    ["key", "binding", ..] => "key binding".to_owned(),
                    [first, "listener"] => format!("{first} listener"),
                    [first, "window", ..] | [first, "provider", ..] => {
                        format!("{first} {}", words[1])
                    }
                    _ => words[0].to_owned(),
                }
            })
            .collect();
        assert_eq!(kinds, contributions, "{name}");
        assert!(
            manifest
                .strings
                .iter()
                .any(|strings| strings.locale == "en"),
            "{name}: the texts are read"
        );
        registered(&registry, read.manifest.clone()).unwrap_or_else(|error| panic!("{error}"));
    }
    let todo = registry.plugin("acme.todo").expect("registered");
    assert_eq!(todo.trust, TrustLevel::ThirdParty);
    assert_eq!(
        todo.permissions.files.read,
        [FileScope::Project],
        "the permissions are read"
    );
    assert_eq!(
        registry.plugin_name("acme.no-console", "ru").as_deref(),
        Some("Без console.log")
    );
    let read = read_folder(&folder("acme.todo"), "acme.todo").unwrap();
    let Some(Contribution::Setting(setting)) = read.manifest.contributions.last() else {
        panic!("the setting is the last one");
    };
    assert_eq!(setting.default, SettingValue::Text("TODO|FIXME".to_owned()));
}

/// PL-2: what is absent is what the rule says — `main` with code is `src/main.ts`, a list is empty, a `bool`
/// false, a record of such fields what an empty table gives; the values of settings are TOML of their kind.
#[test]
fn pl2_what_is_absent_follows_the_rule_of_the_guide() {
    let (manifest, _) = parse(
        &text(
            "implementation = \"ts\"\nactivation = [{ language = \"toml\" }, { project-file = \"package.json\" }]\n\
             [permissions]\nclipboard = [\"read\"]\n[[setting]]\nkey = \"acme.test.count\"\nkind = \"integer\"\n\
             default = 3\ndescription-key = \"name\"\n[[setting]]\nkey = \"acme.test.words\"\nkind = \"texts\"\n\
             default = [\"a\", \"b\"]\ndescription-key = \"name\"\n",
        ),
        "acme.test",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(manifest.main.as_deref(), Some(DEFAULT_MAIN));
    assert_eq!(
        manifest.activation,
        [
            ActivationEvent::Language("toml".into()),
            ActivationEvent::ProjectFile("package.json".into())
        ]
    );
    let permissions = manifest.permissions.expect("asked");
    assert_eq!(permissions.clipboard, [ClipboardAccess::Read]);
    assert!(permissions.files.read.is_empty() && !permissions.secrets);
    let defaults: Vec<_> = manifest
        .contributions
        .iter()
        .map(|contribution| match contribution {
            Contribution::Setting(setting) => setting.default.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        defaults,
        [
            SettingValue::Integer(3),
            SettingValue::Texts(vec!["a".into(), "b".into()])
        ]
    );
    let (without_code, starts) = parse(&text(""), "acme.test").unwrap();
    assert_eq!(
        (without_code.main, without_code.implementation),
        (None, None)
    );
    assert!(starts.is_empty());
}

/// PL-2, AG-6: an error of `plugin.toml` has its code, the line and the column of the file, what was expected
/// and how to fix it; a key the record does not have is an error.
#[test]
fn ag6_an_error_of_plugin_toml_has_a_code_and_a_place_in_the_file() {
    for (rest, code, place, message) in [
        ("main = ", "manifest.syntax", "plugin.toml:5:8", ""),
        (
            "nmae = \"x\"",
            "manifest.unknown-key",
            "plugin.toml:5:1",
            "unknown key `nmae`",
        ),
        (
            "[[comand]]\nid = \"acme.test.a\"",
            "manifest.unknown-key",
            "plugin.toml:5:3",
            "unknown key `comand`",
        ),
        (
            "[[command]]\nid = \"acme.test.a\"\ntitle-key = \"name\"\ntitel = \"x\"",
            "manifest.unknown-key",
            "plugin.toml:8:1",
            "unknown key `titel`",
        ),
        (
            "[[command]]\nid = \"acme.test.a\"",
            "manifest.missing-key",
            "plugin.toml:5:1",
            "`command[0]`: the key `title-key` is missing",
        ),
        (
            "implementation = \"go\"",
            "manifest.unknown-value",
            "plugin.toml:5:18",
            "`implementation`: unknown value `go`",
        ),
        (
            "implementation = 1",
            "manifest.wrong-type",
            "plugin.toml:5:18",
            "an integer where one of \"ts\", \"rust\" is expected",
        ),
        (
            "[[tool-window]]\nid = \"acme.test.w\"\ntitle-key = \"name\"\nlocation = \"botom\"",
            "manifest.unknown-value",
            "plugin.toml:8:12",
            "`tool-window[0].location`: unknown value `botom`",
        ),
        (
            "[[menu-item]]\nmenu = \"tool-window\"\ncommand = \"acme.test.a\"",
            "manifest.wrong-type",
            "plugin.toml:6:8",
            "`menu-item[0].menu`: `tool-window` needs a value",
        ),
        (
            "[[menu-item]]\nmenu = { editor = \"x\" }\ncommand = \"acme.test.a\"",
            "manifest.wrong-type",
            "plugin.toml:6:8",
            "`editor` has no value",
        ),
        (
            "[[status-item]]\nid = \"acme.test.s\"\nside = \"left\"\norder = 4294967296",
            "manifest.wrong-type",
            "plugin.toml:8:9",
            "`status-item[0].order`: 4294967296 is out of range",
        ),
        (
            "[permissions]\nfile = { read = [\"project\"] }",
            "manifest.unknown-key",
            "plugin.toml:6:1",
            "unknown key `file`",
        ),
        (
            "[permissions]\nfiles = { read = [\"projekt\"] }",
            "manifest.unknown-value",
            "plugin.toml:6:19",
            "`permissions.files.read[0]`: unknown value `projekt`",
        ),
        (
            "activation = [\"language\"]",
            "manifest.wrong-type",
            "plugin.toml:5:15",
            "`activation[0]`: `language` needs a value",
        ),
    ] {
        let source = text(rest);
        let (found_code, found_place, found_message) = error_of(&source);
        assert_eq!(
            (found_code.as_str(), found_place.as_str()),
            (code, place),
            "{rest}: {found_message}"
        );
        assert!(
            found_message.contains(message),
            "{rest}: `{found_message}` does not say `{message}`"
        );
    }
    let missing = parse("name-key = \"x\"", "acme.test").unwrap_err();
    assert_eq!(missing.code, "manifest.missing-key");
    assert_eq!(missing.place, "plugin acme.test, plugin.toml");
    assert!(missing.message.contains("`id`"), "{missing:?}");
    assert!(!missing.fix.is_empty() && !missing.expected.is_empty());
}

/// AG-6: an error of the registry about a contribution of `plugin.toml` points at the line of its table.
#[test]
fn ag6_an_error_of_the_registry_points_at_the_line_of_its_contribution() {
    let source = text(
        "implementation = \"ts\"\n\n[[command]]\nid = \"acme.test.a\"\ntitle-key = \"name\"\n\n\
         [[command]]\nid = \"other.b\"\ntitle-key = \"name\"\n",
    );
    let (mut manifest, starts) = parse(&source, "acme.test").unwrap();
    manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "name = \"Test\"".into(),
    }];
    let read = ReadManifest {
        manifest,
        starts,
        file: MANIFEST.to_owned(),
        pictures: Pictures::new(),
    };
    let error = registered(&Registry::new(), read.manifest.clone()).unwrap_err();
    let error = read.locate(error);
    assert_eq!(error.code, "contribution.foreign-id", "{error}");
    let source = error.source.expect("placed");
    assert_eq!(
        source.to_string(),
        "plugin.toml:11:1",
        "the second [[command]]"
    );

    let unplaced = ApiError::new("plugin.duplicate", "plugin acme.test", "", "", "");
    let unplaced = read.locate(unplaced).source.expect("placed at the start");
    assert_eq!(unplaced.to_string(), "plugin.toml:1:1");
}

/// PL-2, QA-4, AG-6: the texts are `strings/<locale>.toml`; a file named after no language and a text that is not
/// TOML are errors with their place, a file that is not UTF-8 or too big too.
#[test]
fn ag6_the_files_of_the_folder_are_checked_with_their_places() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    std::fs::write(root.join(MANIFEST), text("")).unwrap();
    std::fs::create_dir(root.join(STRINGS)).unwrap();
    let strings = root.join(STRINGS).join("en.toml");
    std::fs::write(&strings, "name = \"Test\"\nbroken = \n").unwrap();
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "manifest.syntax");
    assert_eq!(error.source.unwrap().to_string(), "strings/en.toml:2:10");

    std::fs::write(&strings, "name = \"Test\"").unwrap();
    std::fs::write(root.join(STRINGS).join("english.toml"), "").unwrap();
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "manifest.invalid-locale");
    std::fs::remove_file(root.join(STRINGS).join("english.toml")).unwrap();
    let read = read_folder(root, "acme.test").unwrap();
    assert_eq!(read.manifest.strings.len(), 1);

    std::fs::write(root.join(MANIFEST), b"id = \"acme.test\"\n# \xff\n").unwrap();
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "manifest.not-utf8");
    assert_eq!(error.source.unwrap().to_string(), "plugin.toml:2:3");

    let big = format!("{}\n# {}\n", text(""), "x".repeat(MAX_FILE as usize));
    std::fs::write(root.join(MANIFEST), big).unwrap();
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "manifest.too-big");

    std::fs::remove_file(root.join(MANIFEST)).unwrap();
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "plugin.missing-file");
    assert_eq!(error.place, "plugin acme.test, plugin.toml");
}

/// PL-16, REL-1: `plugin.toml` comes from anybody. Deep nesting, long arrays and many keys up to the limit of the
/// size are an answer, not a crash of the process or a hang.
#[test]
fn pl16_a_hostile_plugin_toml_is_an_error_not_a_crash() {
    let deep = (MAX_FILE as usize - 100) / 2;
    for hostile in [
        format!("a = {}{}", "[".repeat(deep), "]".repeat(deep)),
        format!("a = {}", "{ b = ".repeat(deep / 6)),
        format!("[{}]", "a.".repeat(deep - 2) + "a"),
        format!("id = [{}]", "1, ".repeat(deep / 3)),
        (0..30_000).map(|key| format!("k{key} = 1\n")).collect(),
    ] {
        assert!(hostile.len() <= MAX_FILE as usize, "{}", hostile.len());
        let started = std::time::Instant::now();
        let error = parse(&hostile, "acme.test").expect_err("not a manifest");
        assert!(
            error.code.starts_with("manifest."),
            "{}: {error}",
            &hostile[..20]
        );
        println!("{}: {:?}", error.code, started.elapsed());
    }
}

/// The reader knows every contribution of the contract: it is generated from the WIT files, and a test of the
/// generator fails when it is not generated again (`ar2_pl2_plugin_toml_and_its_reader_match_the_wit_files`).
#[test]
fn pl2_every_contribution_of_the_contract_is_an_array_of_tables() {
    for case in contributions() {
        let source = text(&format!("[[{case}]]\n"));
        // Empty, a contribution misses its keys, or has none that are required.
        if let Err(error) = parse(&source, "acme.test") {
            let unknown = format!("unknown key `{case}`");
            assert!(!error.message.contains(&unknown), "{case}: {error}");
        }
    }
    assert_eq!(contributions().len(), 24);
}

/// UI-18, PL-4: the icons `add` and `locate` of the contract 0.4.2 are read from `plugin.toml` of a plugin for 0.4.2,
/// and the registry takes it.
#[test]
fn ui18_pl4_a_plugin_names_the_icons_add_and_locate() {
    let manifest = "id = \"acme.test\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.2\"\n\
                    [[command]]\nid = \"acme.test.new\"\ntitle-key = \"name\"\n\
                    [[command]]\nid = \"acme.test.show\"\ntitle-key = \"name\"\n\
                    [[tool-window]]\nid = \"acme.test.w\"\ntitle-key = \"name\"\nlocation = \"left\"\n\
                    toggle-command = \"acme.test.show\"\ncontent = \"tree\"\n\
                    actions = [{ command = \"acme.test.new\", icon = { action = \"add\" } }, \
                    { command = \"acme.test.show\", icon = { action = \"locate\" } }]\n";
    let (mut manifest, _) = parse(manifest, "acme.test").unwrap_or_else(|error| panic!("{error}"));
    // The texts come from `strings/en.toml` of the folder.
    manifest
        .strings
        .push(webcyclone_core::api::manifest::StringResource {
            locale: "en".into(),
            toml: "name = \"Test\"\n".into(),
        });
    let icons: Vec<_> = manifest
        .contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::ToolWindow(window) => {
                Some(window.actions.iter().map(|action| action.icon.clone()))
            }
            _ => None,
        })
        .flatten()
        .collect();
    use webcyclone_core::api::icons::{ActionIcon, Icon};
    assert_eq!(
        icons,
        [
            Icon::Action(ActionIcon::Add),
            Icon::Action(ActionIcon::Locate)
        ]
    );
    let registry = Registry::new();
    registered(&registry, manifest).unwrap();
}

/// PL-9, SEC-1, AG-6 (docs/decisions/0216, section 5): a plugin names its own pictures: files of shapes right in its
/// folder `icons`. The host reads and checks them all with the manifest; one that is not there, that has more than
/// shapes, or that is a link is an error with its place. The registry has them for the window.
#[test]
fn s7_pl9_the_pictures_of_a_plugin_are_read_and_checked_with_its_manifest() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let window = |picture: &str| {
        text(&format!(
            "implementation = \"ts\"\n\n[[command]]\nid = \"acme.test.show\"\ntitle-key = \"name\"\n\n\
             [[tool-window]]\nid = \"acme.test.w\"\ntitle-key = \"name\"\nlocation = \"left\"\n\
             icon = {{ picture = \"{picture}\" }}\ntoggle-command = \"acme.test.show\"\ncontent = \"tree\"\n"
        ))
    };
    let write = |path: &str, text: &str| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write(MANIFEST, &window("icons/words.svg"));
    write("strings/en.toml", "name = \"Test\"");
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "icons.invalid-picture", "{error}");
    assert_eq!(error.place, "plugin acme.test, tool window acme.test.w");
    assert!(error.source.is_some(), "at the line of the window");

    let words = "<svg viewBox=\"0 0 16 16\"><path d=\"M1 1L2 2\"/></svg>\n";
    write("icons/words.svg", words);
    write("icons/other.svg", "<svg/>");
    write("icons/notes.txt", "not a picture, not read\n");
    let read = read_folder(root, "acme.test").unwrap();
    let names: Vec<_> = read.pictures.keys().cloned().collect();
    assert_eq!(names, ["icons/other.svg", "icons/words.svg"]);
    let registry = Registry::new();
    registry.set_pictures("acme.test", read.pictures.clone());
    registered(&registry, read.manifest).unwrap();
    let picture = |path: &str| registry.picture("acme.test", path);
    assert_eq!(
        picture("icons/words.svg").as_deref(),
        Some(words.as_bytes())
    );
    assert_eq!(picture("icons/gone.svg"), None);
    assert_eq!(registry.picture("acme.other", "icons/words.svg"), None);

    // One that no contribution names is checked too: the code may name it.
    write("icons/other.svg", "<svg><script>x()</script></svg>");
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "icons.invalid-picture");
    assert_eq!(error.place, "plugin acme.test, icons/other.svg");
    assert!(error.message.contains("`<script`"), "{error}");
    std::fs::remove_file(root.join("icons/other.svg")).unwrap();
    std::os::unix::fs::symlink(root.join("icons/words.svg"), root.join("icons/link.svg")).unwrap();
    let error = read_folder(root, "acme.test").unwrap_err();
    assert_eq!(error.code, "manifest.not-a-file", "{error}");
    std::fs::remove_file(root.join("icons/link.svg")).unwrap();

    // Out of the folder of the pictures: the registry refuses the name itself.
    for outside in [
        "../words.svg",
        "words.svg",
        "icons/a/words.svg",
        "/etc/a.svg",
    ] {
        write(MANIFEST, &window(outside));
        let error = read_folder(root, "acme.test").unwrap_err();
        assert_eq!(error.code, "icons.invalid-picture", "{outside}");
    }
}

/// PL-15 (docs/decisions/0216, section 5): who made a plugin is one printable line that is not the name of the product.
#[test]
fn s7_pl15_the_author_of_a_plugin_is_one_line_that_is_not_the_product() {
    let of = |author: &str| {
        let source = format!("author = {author:?}\n{}", text(""));
        let (mut manifest, _) = parse(&source, "acme.test").unwrap();
        manifest.strings = vec![StringResource {
            locale: "en".into(),
            toml: "name = \"Test\"".into(),
        }];
        let registry = Registry::new();
        let answer = registered(&registry, manifest).map_err(|error| error.code);
        let info = registry.plugin("acme.test");
        answer.map(|()| info.and_then(|info| info.author))
    };
    assert_eq!(of("Jane Doe"), Ok(Some("Jane Doe".to_owned())));
    for bad in ["WebCyclone Team", "two\nlines", " ", &"x".repeat(65)] {
        assert_eq!(of(bad), Err("plugin.invalid-name".to_owned()), "{bad:?}");
    }
}
