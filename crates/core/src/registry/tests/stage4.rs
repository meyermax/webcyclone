//! The contract 0.4.0 (docs/decisions/0070): the id and the code of a third-party plugin, the points that stage
//! 4 opens and adds. Each rule takes the right manifest and refuses a wrong one with a code that says why.

use super::*;
use crate::{
    Contested,
    api::{
        downloads::DownloadContent,
        language_servers::{ProgramPlace, ServerCommand, ServerDownload, ServerProgram},
        languages::{Delimiters, Grammar, Language},
        manifest::{
            ActivationEvent, ClipboardAccess, FilePermissions, FileScope, Implementation,
            Permissions,
        },
        status_bar::Status,
        tool_windows::{CellKind, TableColumn, TableContent},
    },
    id::RESERVED,
};

fn third_party(id: &str, contributions: Vec<Contribution>) -> Result<PluginId, ApiError> {
    Registry::new().register(full_plugin(id, contributions), TrustLevel::ThirdParty)
}

/// A plugin in TypeScript that starts from `src/main.ts`.
fn with_code(id: &str, contributions: Vec<Contribution>) -> Plugin {
    let mut plugin = full_plugin(id, contributions);
    plugin.manifest.implementation = Some(Implementation::Ts);
    plugin.manifest.main = Some("src/main.ts".into());
    plugin
}

/// The code and a part of the message of the error, the trust level, the change of a good manifest.
type Case = (&'static str, &'static str, TrustLevel, fn(&mut Manifest));

fn refused(result: Result<PluginId, ApiError>, code: &str, message: &str) -> ApiError {
    let error = match result {
        Ok(plugin) => panic!("{plugin} was registered; expected {code}: {message}"),
        Err(error) => error,
    };
    assert_eq!(error.code, code, "{error}");
    assert!(
        error.message.contains(message),
        "`{message}` is not in: {error}"
    );
    assert_complete(&error);
    error
}

/// PL-2, PL-20: a third-party plugin is called by its author and never by a name of the product, so it can
/// take neither the name of a built-in plugin nor its namespace, whichever comes first (backlog, 0069).
#[test]
fn pl2_a_third_party_plugin_has_an_author_and_not_a_name_of_the_product() {
    let error = refused(
        third_party("hello", Vec::new()),
        "plugin.short-id",
        "one segment",
    );
    assert_eq!(error.place, "plugin hello");
    assert_eq!(error.fix, "name it `<author>.hello`");
    for first in RESERVED {
        let id = format!("{first}.extra");
        let error = refused(third_party(&id, Vec::new()), "plugin.reserved-id", first);
        assert_eq!(error.place, format!("plugin {id}"));
    }
    for id in ["acme.git", "acme.hello", "git-tools.status", "a.b.c"] {
        third_party(id, Vec::new()).unwrap_or_else(|error| panic!("{id}: {error}"));
    }
    // A built-in plugin is called as the product decides.
    for id in ["git", "hello", "ui"] {
        let built_in = Registry::new().register(plugin(id, Vec::new()), TrustLevel::BuiltIn);
        built_in.unwrap_or_else(|error| panic!("{id}: {error}"));
    }
    // The built-in plugin `git` and a third-party `acme.git` live together; a third-party `git.extra` is
    // refused also when the built-in one is not there (a build without it).
    let registry = Registry::new();
    register(&registry, plugin("git", Vec::new())).unwrap();
    registry
        .register(full_plugin("acme.git", Vec::new()), TrustLevel::ThirdParty)
        .unwrap();
}

/// The names of the core and of the built-in plugins of the product are reserved: the crates say what they
/// are, so a new built-in plugin without its name in the list fails here.
#[test]
fn pl2_the_reserved_names_are_the_ones_of_the_product() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../builtin");
    let mut built_in: Vec<String> = std::fs::read_dir(&crates)
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().join("Cargo.toml").is_file())
        .map(|entry| entry.file_name().to_string_lossy().replace('_', "-"))
        .collect();
    built_in.sort();
    for name in &built_in {
        assert!(RESERVED.contains(&name.as_str()), "{name} is not reserved");
    }
    for core in [
        "ui",
        "navigation",
        "editor",
        "app",
        "data-files",
        "external-tools",
        "file-types",
        "packages",
        "styles",
        "file-encodings",
        "own-menus",
        "quick-lists",
        "markdown",
        "shell",
    ] {
        assert!(RESERVED.contains(&core), "{core}");
    }
    for name in RESERVED {
        assert!(crate::id::is_segment(name), "{name}");
    }
}

/// PL-2, PL-3: only a third-party plugin names its code, and the fields agree; a built-in one is linked in.
#[test]
fn pl2_pl3_the_code_of_a_plugin_is_in_the_manifest_of_a_third_party_plugin() {
    let registry = Registry::new();
    let mut plugin = with_code("acme.hello", vec![command("acme.hello.greet").into()]);
    plugin.manifest.activation = vec![
        ActivationEvent::Language("json".into()),
        ActivationEvent::ProjectFile("package.json".into()),
    ];
    plugin.manifest.permissions = Some(Permissions {
        secrets: true,
        ..Permissions::default()
    });
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
    let info = registry.plugin("acme.hello").unwrap();
    let code = info.code.unwrap();
    assert_eq!(code.implementation, Implementation::Ts);
    assert_eq!(code.main, "src/main.ts");
    assert_eq!(code.activation.len(), 2);
    assert!(info.permissions.secrets);
    // Without code a plugin asks for what its server needs.
    let mut server = full_plugin(
        "acme.taplo",
        vec![language_server("acme.taplo.server").into()],
    );
    server.manifest.permissions = Some(Permissions {
        processes: vec!["server".into()],
        ..Permissions::default()
    });
    let registry = Registry::new();
    registry.register(server, TrustLevel::ThirdParty).unwrap();
    let info = registry.plugin("acme.taplo").unwrap();
    assert_eq!(info.code, None);
    assert_eq!(info.permissions.processes, ["server"]);
    // Without code: themes only. A built-in plugin has none either.
    third_party("acme.night", vec![theme("acme.night.theme").into()]).unwrap();
    let registry = Registry::new();
    registry
        .register(
            full_plugin("acme.night", Vec::new()),
            TrustLevel::ThirdParty,
        )
        .unwrap();
    assert_eq!(registry.plugin("acme.night").unwrap().code, None);

    let cases: Vec<Case> = vec![
        (
            "manifest.built-in-fields",
            "a built-in plugin names",
            TrustLevel::BuiltIn,
            |m| {
                m.implementation = Some(Implementation::Ts);
                m.main = Some("src/main.ts".into());
            },
        ),
        (
            "manifest.built-in-fields",
            "a built-in plugin names",
            TrustLevel::BuiltIn,
            |m| {
                m.permissions = Some(Permissions::default());
            },
        ),
        (
            "manifest.unsupported-implementation",
            "stage 6",
            TrustLevel::ThirdParty,
            |m| {
                m.implementation = Some(Implementation::Rust);
            },
        ),
        (
            "manifest.missing-main",
            "no file it starts from",
            TrustLevel::ThirdParty,
            |m| {
                m.main = None;
            },
        ),
        (
            "manifest.invalid-path",
            "`../main.ts`",
            TrustLevel::ThirdParty,
            |m| {
                m.main = Some("../main.ts".into());
            },
        ),
        (
            "manifest.invalid-path",
            "`/src/main.ts`",
            TrustLevel::ThirdParty,
            |m| {
                m.main = Some("/src/main.ts".into());
            },
        ),
        (
            "manifest.main-without-implementation",
            "`main`",
            TrustLevel::ThirdParty,
            |m| {
                m.implementation = None;
            },
        ),
        (
            "manifest.activation-without-implementation",
            "`activation`",
            TrustLevel::ThirdParty,
            |m| {
                (m.implementation, m.main) = (None, None);
                m.activation = vec![ActivationEvent::Language("json".into())];
            },
        ),
        (
            "manifest.invalid-activation",
            "`./package.json`",
            TrustLevel::ThirdParty,
            |m| {
                m.activation = vec![ActivationEvent::ProjectFile("./package.json".into())];
            },
        ),
        ("languages.unknown", "`toml`", TrustLevel::ThirdParty, |m| {
            m.activation = vec![ActivationEvent::Language("toml".into())];
        }),
    ];
    for (code, message, trust, change) in cases {
        let mut plugin = with_code("acme.hello", Vec::new());
        change(&mut plugin.manifest);
        let error = refused(Registry::new().register(plugin, trust), code, message);
        assert!(error.place.starts_with("plugin acme.hello, "), "{error}");
    }
    // The language of an activation may come with the plugin itself.
    let mut plugin = with_code("acme.toml", vec![language("toml").into()]);
    plugin.manifest.activation = vec![ActivationEvent::Language("toml".into())];
    Registry::new()
        .register(plugin, TrustLevel::ThirdParty)
        .unwrap();
}

/// PL-14: each permission names what it is about in its own form; `plugin.toml` asks, a person allows.
#[test]
fn pl14_a_permission_names_what_it_is_about() {
    let asking = |permissions: Permissions| {
        let mut plugin = with_code("acme.a", Vec::new());
        plugin.manifest.permissions = Some(permissions);
        Registry::new().register(plugin, TrustLevel::ThirdParty)
    };
    let all = Permissions {
        files: FilePermissions {
            read: vec![FileScope::Project, FileScope::Path("~/notes".into())],
            write: vec![FileScope::Path("/tmp/out".into())],
        },
        network: vec!["registry.npmjs.org".into(), "*.example.com".into()],
        processes: vec![
            "eslint".into(),
            "node_modules/.bin/eslint".into(),
            "/usr/bin/env".into(),
        ],
        clipboard: vec![ClipboardAccess::Read, ClipboardAccess::Write],
        secrets: true,
        commands: vec!["git.fetch".into()],
    };
    asking(all.clone()).unwrap();
    let cases = [
        (
            "permissions.invalid-path",
            "`notes`",
            Permissions {
                files: FilePermissions {
                    read: vec![FileScope::Path("notes".into())],
                    write: Vec::new(),
                },
                ..all.clone()
            },
        ),
        (
            "permissions.invalid-path",
            "`~/../etc`",
            Permissions {
                files: FilePermissions {
                    read: Vec::new(),
                    write: vec![FileScope::Path("~/../etc".into())],
                },
                ..all.clone()
            },
        ),
        (
            "permissions.invalid-host",
            "`https://example.com`",
            Permissions {
                network: vec!["https://example.com".into()],
                ..all.clone()
            },
        ),
        (
            "permissions.invalid-host",
            "`example.com:443`",
            Permissions {
                network: vec!["example.com:443".into()],
                ..all.clone()
            },
        ),
        (
            "permissions.invalid-program",
            "`../bin/eslint`",
            Permissions {
                processes: vec!["../bin/eslint".into()],
                ..all.clone()
            },
        ),
        (
            "permissions.invalid-command",
            "`Git Push`",
            Permissions {
                commands: vec!["Git Push".into()],
                ..all.clone()
            },
        ),
    ];
    for (code, message, permissions) in cases {
        let error = refused(asking(permissions), code, message);
        assert!(
            error.place.starts_with("plugin acme.a, permissions"),
            "{error}"
        );
    }
}

/// PL-8: a third-party plugin publishes diagnostics and gives the quick fixes of them for any language; the
/// rest of what a provider does comes from built-in plugins and language servers (docs/decisions/0069).
#[test]
fn pl8_a_third_party_language_provider_gives_quick_fixes_only() {
    let checks = |features: Vec<Feature>| LanguageProvider {
        languages: Vec::new(),
        features,
        ..language_provider("acme.a.checks")
    };
    third_party("acme.a", vec![checks(vec![Feature::CodeActions]).into()]).unwrap();
    third_party("acme.a", vec![checks(Vec::new()).into()]).unwrap();
    for feature in [
        Feature::Completion,
        Feature::Hover,
        Feature::Usages,
        Feature::Formatting,
        Feature::LineMarks,
        Feature::DocumentHighlights,
        Feature::CompletionStops,
        Feature::InlayHints,
        Feature::CallHierarchy,
        Feature::TypeHierarchy,
        Feature::CodeActionPreviews,
        Feature::Members,
        Feature::SourceDefinitions,
    ] {
        let provider = checks(vec![Feature::CodeActions, feature, Feature::Implementation]);
        let error = refused(
            third_party("acme.a", vec![provider.into()]),
            "contribution.trust",
            "a language provider with features other than code-actions",
        );
        assert_eq!(
            error.place,
            "plugin acme.a, language provider acme.a.checks"
        );
    }
    // A built-in provider may have them all, and may be for all languages too.
    let registry = Registry::new();
    let all = checks(language_provider("a.language").features);
    let all = LanguageProvider {
        id: "a.checks".into(),
        ..all
    };
    register(&registry, full_plugin("a", vec![all.into()])).unwrap();
}

/// PL-11: a language of a plugin takes nothing of another language, and the core knows the files of it.
#[test]
fn pl11_a_language_of_a_plugin_takes_nothing_of_another_one() {
    let registry = Registry::new();
    let toml = Language {
        extensions: vec!["toml".into()],
        file_names: vec!["Cargo.lock".into()],
        ..language("toml")
    };
    registry
        .register(
            full_plugin("acme.toml", vec![toml.clone().into()]),
            TrustLevel::ThirdParty,
        )
        .unwrap();
    assert_eq!(registry.language_of("a/Cargo.toml"), "toml");
    assert_eq!(registry.language_of("Cargo.lock"), "toml");
    assert_eq!(registry.language_of("SRC/A.TOML"), "toml");
    assert_eq!(registry.language_of("a.ts"), "typescript");
    assert_eq!(registry.language_of("Makefile"), "plaintext");

    let cases = [
        (
            "the name `json` is taken by a built-in language",
            language("json"),
        ),
        (
            "`.ts` is taken by the built-in language `typescript`",
            Language {
                extensions: vec!["ts".into()],
                ..language("types")
            },
        ),
        (
            "`tsconfig.json` is taken by the built-in language `jsonc`",
            Language {
                file_names: vec!["tsconfig.json".into()],
                ..language("configs")
            },
        ),
        (
            "the name `toml` is taken by the language `toml` of the plugin acme.toml",
            language("toml"),
        ),
        (
            "`.toml` is taken by the language `toml` of the plugin acme.toml",
            Language {
                extensions: vec!["toml".into()],
                ..language("tml")
            },
        ),
        (
            "`Cargo.lock` is taken by the language `toml` of the plugin acme.toml",
            Language {
                file_names: vec!["Cargo.lock".into()],
                ..language("locks")
            },
        ),
    ];
    for (message, language) in cases {
        let other = full_plugin("acme.other", vec![language.into()]);
        let error = refused(
            registry.register(other, TrustLevel::ThirdParty),
            "languages.taken",
            message,
        );
        assert!(
            error.place.starts_with("plugin acme.other, language "),
            "{error}"
        );
    }
    // Two of one manifest are two languages too.
    let twice = vec![
        language("ini").into(),
        Language {
            extensions: vec!["ini".into()],
            ..language("cfg")
        }
        .into(),
    ];
    refused(
        third_party("acme.ini", twice),
        "languages.taken",
        "`.ini` is taken by the language `ini`",
    );

    let invalid = [
        (
            "`Toml` is not a name of a language",
            Language { ..language("Toml") },
        ),
        (
            "`acme.toml` is not a name of a language",
            Language {
                ..language("acme.toml")
            },
        ),
        (
            "`.toml` is not an extension",
            Language {
                extensions: vec![".toml".into()],
                ..language("a1")
            },
        ),
        (
            "`dir/Cargo.lock` is not a name of a file",
            Language {
                file_names: vec!["dir/Cargo.lock".into()],
                ..language("a2")
            },
        ),
        (
            "a comment or a pair of delimiters is empty",
            Language {
                brackets: vec![Delimiters {
                    open: "[".into(),
                    close: String::new(),
                }],
                ..language("a3")
            },
        ),
    ];
    for (message, language) in invalid {
        refused(
            third_party("acme.bad", vec![language.into()]),
            "languages.invalid-language",
            message,
        );
    }
    let grammar = |module: &str, highlights: &str| Language {
        grammar: Some(Grammar {
            module: module.into(),
            highlights: highlights.into(),
            folds: None,
            structure: None,
            injections: None,
        }),
        ..language("a4")
    };
    third_party(
        "acme.good",
        vec![grammar("grammar/toml.wasm", "grammar/highlights.scm").into()],
    )
    .unwrap();
    for (module, highlights, message) in [
        (
            "/grammar/toml.wasm",
            "highlights.scm",
            "`/grammar/toml.wasm`",
        ),
        ("../toml.wasm", "highlights.scm", "`../toml.wasm`"),
        ("toml.so", "highlights.scm", "`toml.so`"),
        ("toml.wasm", "highlights.txt", "`highlights.txt`"),
    ] {
        refused(
            third_party("acme.bad", vec![grammar(module, highlights).into()]),
            "languages.invalid-grammar",
            message,
        );
    }
}

/// PL-6, PL-11: listeners, providers and servers name known languages: built-in ones or ones of plugins.
#[test]
fn pl11_a_contribution_names_a_language_that_there_is() {
    let listener = |language: &str| -> Contribution {
        DocumentListener {
            languages: vec![language.into()],
            selections: true,
        }
        .into()
    };
    let error = refused(
        third_party("acme.a", vec![listener("toml")]),
        "languages.unknown",
        "`toml`",
    );
    assert!(
        error
            .expected
            .contains("a language that a plugin contributes"),
        "{error}"
    );
    third_party("acme.a", vec![listener("toml"), language("toml").into()]).unwrap();
    let registry = Registry::new();
    registry
        .register(
            full_plugin("acme.toml", vec![language("toml").into()]),
            TrustLevel::ThirdParty,
        )
        .unwrap();
    registry
        .register(
            full_plugin("acme.lint", vec![listener("toml")]),
            TrustLevel::ThirdParty,
        )
        .unwrap();
    let server = LanguageServer {
        languages: vec!["yaml".into()],
        ..language_server("acme.b.server")
    };
    refused(
        third_party("acme.b", vec![server.into()]),
        "languages.unknown",
        "`yaml`",
    );
}

/// PL-11, SEC-3: a language server is a program of the system, of the plugin or of the project, or a pinned
/// download.
#[test]
fn pl11_a_language_server_names_its_program_and_its_download_is_pinned() {
    let with_program = |program: ServerProgram| LanguageServer {
        program,
        ..language_server("acme.a.server")
    };
    let command = |program: &str, place| {
        ServerProgram::Command(ServerCommand {
            program: program.into(),
            place,
            arguments: Vec::new(),
        })
    };
    let download = |url: &str, sha512: &str, file: &str, runner: Option<&str>| {
        ServerProgram::Download(ServerDownload {
            url: url.into(),
            sha512: sha512.into(),
            content: DownloadContent::TarGz,
            file: file.into(),
            runner: runner.map(str::to_owned),
            arguments: vec!["--stdio".into()],
        })
    };
    let sha512 = format!("{}==", "a".repeat(86));
    let url = "https://registry.npmjs.org/server/-/server-1.0.0.tgz";
    for program in [
        command("taplo", ProgramPlace::System),
        command("/usr/local/bin/taplo", ProgramPlace::System),
        command("bin/server", ProgramPlace::Plugin),
        command("node_modules/.bin/server", ProgramPlace::Project),
        download(url, &sha512, "package/out/server.js", Some("node")),
        download(url, &sha512, "server", None),
    ] {
        third_party("acme.a", vec![with_program(program.clone()).into()])
            .unwrap_or_else(|error| panic!("{program:?}: {error}"));
    }
    for (program, code, message) in [
        (
            command("bin/taplo", ProgramPlace::System),
            "language-servers.invalid-program",
            "`bin/taplo`",
        ),
        (
            command("../server", ProgramPlace::Plugin),
            "language-servers.invalid-program",
            "`../server`",
        ),
        (
            command("/abs/server", ProgramPlace::Project),
            "language-servers.invalid-program",
            "`/abs/server`",
        ),
        (
            download("http://example.com/s.tgz", &sha512, "s", None),
            "language-servers.invalid-server",
            "not a secure address",
        ),
        (
            download(url, "abc", "s", None),
            "language-servers.invalid-server",
            "is not a sha512",
        ),
        (
            download(url, &sha512, "../s", None),
            "language-servers.invalid-program",
            "`../s`",
        ),
        (
            download(url, &sha512, "s.js", Some("bin/node")),
            "language-servers.invalid-program",
            "`bin/node`",
        ),
    ] {
        let error = refused(
            third_party("acme.a", vec![with_program(program).into()]),
            code,
            message,
        );
        assert_eq!(error.place, "plugin acme.a, language server acme.a.server");
    }
    let without = LanguageServer {
        languages: Vec::new(),
        ..language_server("acme.a.server")
    };
    refused(
        third_party("acme.a", vec![without.into()]),
        "language-servers.invalid-server",
        "no languages",
    );
    let trigger = LanguageServer {
        completion_triggers: vec!["::".into()],
        ..language_server("acme.a.server")
    };
    refused(
        third_party("acme.a", vec![trigger.into()]),
        "language-servers.invalid-server",
        "`::`",
    );
    for (feature, name) in [
        (Feature::DocumentHighlights, "`document-highlights`"),
        (Feature::CompletionStops, "`completion-stops`"),
        (Feature::InlayHints, "`inlay-hints`"),
        (Feature::CallHierarchy, "`call-hierarchy`"),
        (Feature::TypeHierarchy, "`type-hierarchy`"),
        (Feature::CodeActionPreviews, "`code-action-previews`"),
        (Feature::Members, "`members`"),
        (Feature::SourceDefinitions, "`source-definitions`"),
    ] {
        let built_in_only = LanguageServer {
            features: vec![Feature::Hover, feature],
            ..language_server("acme.a.server")
        };
        refused(
            third_party("acme.a", vec![built_in_only.into()]),
            "language-servers.invalid-server",
            name,
        );
    }
}

/// Questions 41 and 59 of 0050: a confirmation runs a command of its plugin and has its texts.
#[test]
fn pl9_a_confirmation_names_a_command_of_its_plugin() {
    let question = confirmation("acme.a.drop", "acme.a.drop-stash");
    let drop = command("acme.a.drop-stash");
    third_party("acme.a", vec![drop.into(), question.clone().into()]).unwrap();
    let error = refused(
        third_party("acme.a", vec![question.clone().into()]),
        "dialogs.invalid-confirmation",
        "no command `acme.a.drop-stash`",
    );
    assert_eq!(error.place, "plugin acme.a, confirmation acme.a.drop");
    let untitled = Confirmation {
        confirm_key: "drop".into(),
        ..question
    };
    refused(
        third_party(
            "acme.a",
            vec![command("acme.a.drop-stash").into(), untitled.into()],
        ),
        "strings.missing-text",
        "`drop`",
    );
}

/// PL-9: the columns of a table are named and have titles; what is shown before the plugin wakes has its
/// texts too.
#[test]
fn pl9_a_table_has_columns_and_a_status_item_its_first_texts() {
    let table = |columns: Vec<TableColumn>| {
        let window = tool_window(
            "acme.a.plugins",
            ContentKind::Table(TableContent { columns }),
        );
        vec![command("acme.a.command").into(), window.into()]
    };
    let column = |id: &str, title_key: &str| TableColumn {
        id: id.into(),
        title_key: title_key.into(),
        kind: CellKind::Text,
        width: None,
        sortable: true,
    };
    third_party(
        "acme.a",
        table(vec![column("file", "title"), column("time", "title")]),
    )
    .unwrap();
    for (columns, code, message) in [
        (Vec::new(), "tool-windows.invalid-table", "no columns"),
        (
            vec![column("file", "title"), column("file", "title")],
            "tool-windows.invalid-table",
            "`file` is listed twice",
        ),
        (
            vec![column("File", "title")],
            "tool-windows.invalid-table",
            "`File`",
        ),
        (
            vec![column("file", "columns.file")],
            "strings.missing-text",
            "`columns.file`",
        ),
    ] {
        refused(third_party("acme.a", table(columns)), code, message);
    }

    let item = |key: &str| StatusItem {
        initial: Some(Status {
            text: Message::new(key),
            tooltip: None,
            level: crate::api::status_bar::StatusLevel::Normal,
            command: Some("acme.a.command".into()),
            icon: None,
        }),
        ..status_item("acme.a.status")
    };
    third_party("acme.a", vec![item("title").into()]).unwrap();
    refused(
        third_party("acme.a", vec![item("status.idle").into()]),
        "strings.missing-text",
        "`status.idle`",
    );
}

/// L1, PL-11, SEC-1: a plugin of the person may bring a language that a plugin of the program has, and takes nothing by being
/// there: the name and the files are its own when the person gives them, and the ones of the program again when the person
/// takes them back or the plugin is gone. Two plugins of the program do not give way to each other.
#[test]
fn l1_pl11_the_files_of_the_program_are_given_by_the_person() {
    let registry = Registry::new();
    let own = Language {
        extensions: vec!["toml".into(), "lock".into()],
        ..language("toml")
    };
    register(&registry, full_plugin("editor", vec![own.into()])).unwrap();
    let comment = || {
        registry
            .find::<Language>("toml")
            .unwrap()
            .value
            .comment
            .clone()
    };
    assert_eq!(comment().as_deref(), Some("#"));

    let of_the_person = vec![
        Language {
            comment: Some(";".into()),
            extensions: vec!["toml".into(), "tml".into()],
            file_names: vec!["Tomlfile".into()],
            ..language("toml")
        }
        .into(),
        language("lock").into(),
    ];
    registry
        .register(
            full_plugin("acme.toml", of_the_person),
            TrustLevel::ThirdParty,
        )
        .unwrap();
    let of = |language: &str, names: &[&str]| Contested {
        plugin: "acme.toml".into(),
        language: language.into(),
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        of: vec!["toml".into()],
        is_given: false,
    };
    // Of a language with the same name all the files wait for the person, also the ones that the program does not know.
    let contested = [
        of("toml", &["*.tml", "*.toml", "Tomlfile"]),
        of("lock", &["*.lock"]),
    ];
    assert_eq!(registry.contested_languages(), contested);
    assert_eq!(comment().as_deref(), Some("#"), "nobody gave it the name");
    assert_eq!(registry.language_of("a.toml"), "toml");
    assert_eq!(registry.language_of("a.lock"), "toml");

    let give = |languages: &[&str]| {
        let given = languages.iter();
        let given = given.map(|language| ("acme.toml".to_owned(), (*language).to_owned()));
        registry.give_the_files_to(given.collect());
    };
    give(&["lock"]);
    assert_eq!(comment().as_deref(), Some("#"));
    assert_eq!(registry.language_of("a.lock"), "lock");
    let is_given = |at: usize| registry.contested_languages()[at].is_given;
    assert_eq!((is_given(0), is_given(1)), (false, true));
    give(&["lock", "toml"]);
    assert_eq!(comment().as_deref(), Some(";"));
    give(&["toml"]);
    assert_eq!(registry.language_of("a.lock"), "toml", "taken back");

    registry.unregister("acme.toml").unwrap();
    assert_eq!(comment().as_deref(), Some("#"));
    assert_eq!(registry.language_of("a.lock"), "toml");
    assert!(registry.contested_languages().is_empty());
    refused(
        register(&registry, full_plugin("git", vec![language("toml").into()])),
        "languages.taken",
        "the name `toml` is taken by the language `toml` of the plugin editor",
    );
}
