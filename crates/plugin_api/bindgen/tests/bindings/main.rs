//! AR-2: the Rust types of the plugin API are exactly what the WIT files describe.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use wit_parser::{Resolve, Type, TypeDefKind, WorldItem};

mod bridge;
mod engine;
mod generator;
mod manifest;
mod points;
mod recording;
mod sdk;
mod sdk_pages;
mod typescript;
mod world;

/// Set to `1` by `scripts/update-plugin-api.sh`: write the generated file instead of checking it.
const UPDATE: &str = "WEBCYCLONE_UPDATE_PLUGIN_API";

/// Anything but `1` is not a wish to overwrite the file: the check must not pass by accident.
fn is_update(variable: Option<&OsStr>) -> bool {
    variable.is_some_and(|value| value == "1")
}

fn plugin_api() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).parent();
    dir.expect("the crate is inside crates/plugin_api")
        .to_owned()
}

#[test]
fn ar2_the_rust_types_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected =
        generator::generate(&resolve, package).unwrap_or_else(|problem| panic!("{problem}"));
    check_or_update("crates/plugin_api/src/generated.rs", &expected);
}

/// PL-1, PL-17: the values of JavaScript of the engine module, its services and handlers (docs/decisions/0071).
#[test]
fn ar2_pl1_the_bindings_of_the_engine_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected = engine::generate(&world::World::new(&resolve, package));
    check_or_update("crates/plugin_engine/src/generated.rs", &expected);
}

/// PL-1: the bridge between the types of `bindgen!` of wasmtime and the types of the API.
#[test]
fn ar2_pl1_the_conversions_of_the_host_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected = bridge::generate(&world::World::new(&resolve, package));
    check_or_update("crates/plugin_host/src/generated.rs", &expected);
}

/// AG-12: the handlers of the SDK in Rust, the Rust form of `export default { … }`: a handler the contract gets is one
/// more method of its builder, without a change of the SDK by hand (docs/decisions/0126).
#[test]
fn ar2_ag12_the_handlers_of_the_rust_sdk_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected = sdk::generate(&world::World::new(&resolve, package));
    check_or_update("crates/plugin_sdk/src/handlers.rs", &expected);
}

/// AG-12: the handlers the start of a port writes are the ones of the SDK, from the same WIT: a builder method, a
/// parameter or a type of an answer that the SDK does not have would be a start that does not compile
/// (docs/decisions/0130).
#[test]
fn ar2_ag12_the_handlers_of_the_start_of_a_port_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected = sdk::start(&world::World::new(&resolve, package));
    check_or_update("crates/plugin_host/src/port/handlers.rs", &expected);
}

/// AG-7, AG-12: the pages of the SDK in Rust for agents are what the SDK is — the items and texts of its `lib.rs`, its
/// handlers from the WIT, the services and types of its bindings as `wit-bindgen` declares them — so that an agent
/// without the sources writes a port the compiler takes (docs/decisions/0132).
#[test]
fn ar2_ag7_the_pages_of_the_rust_sdk_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let world = world::World::new(&resolve, package);
    let lib_rs = std::fs::read_to_string(repository().join("crates/plugin_sdk/src/lib.rs"))
        .expect("the SDK has its lib.rs");
    let handlers = sdk::handlers(&world);
    check_or_update(
        "docs/agent/rust-sdk.md",
        &sdk_pages::sdk_page(&lib_rs, &handlers, &world.version()),
    );
    let directories = [
        plugin_api().join("wit"),
        repository().join("crates/plugin_engine/wit"),
    ];
    let points = repository().join("docs/agent/points");
    let page = sdk_pages::api_page(&sdk::bindings(&directories), &world.version(), |name| {
        points.join(format!("{name}.md")).is_file()
    });
    for unseen in ["_rt::", "super::", "unsafe", "#[allow"] {
        assert!(!page.contains(unseen), "rust-api.md has `{unseen}`");
    }
    check_or_update("docs/agent/rust-api.md", &page);
}

/// AG-12: the bindings of the SDK in Rust are the world of the engine module of the contract as it is — what the
/// macro of wit-bindgen would write at every build, written once for the version of the contract (docs/decisions/0126).
#[test]
fn ar2_ag12_the_bindings_of_the_rust_sdk_match_the_wit_files() {
    let directories = [
        plugin_api().join("wit"),
        repository().join("crates/plugin_engine/wit"),
    ];
    check_or_update(
        "crates/plugin_sdk/src/bindings.rs",
        &sdk::bindings(&directories),
    );
}

/// AG-9, AG-10: the values of the contract as a recording keeps them, and what it keeps of each function: a
/// function without a class in `recording-classes.txt` fails here with its name (docs/decisions/0095).
#[test]
fn ar2_ag9_ag10_the_values_of_a_recording_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let classes = recording::classes_file(&plugin_api());
    let expected = recording::generate(&world::World::new(&resolve, package), &classes)
        .unwrap_or_else(|problem| panic!("{problem}"));
    check_or_update("crates/plugin_host/src/recording/generated.rs", &expected);
}

/// The WIT files with `what` replaced by `with` in `file`, in a temporary directory.
fn changed_wit(file: &str, what: &str, with: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for entry in std::fs::read_dir(plugin_api().join("wit")).expect("the WIT files") {
        let entry = entry.expect("an entry of wit");
        let mut text = std::fs::read_to_string(entry.path()).expect("a WIT file");
        if entry.file_name() == file {
            assert!(text.contains(what), "{file} has no {what:?}");
            text = text.replacen(what, with, 1);
        }
        std::fs::write(dir.path().join(entry.file_name()), text).expect("a copy of a WIT file");
    }
    dir
}

/// AG-10: a new function of the contract is never recorded before a person decides what of it a recording keeps.
#[test]
fn ag10_a_new_function_without_a_class_stops_the_generation() {
    let delete = "  delete: async func(name: string) -> result<_, api-error>;";
    let peek = "\n  peek: async func(name: string) -> result<option<string>, api-error>;";
    let dir = changed_wit("secrets.wit", delete, &format!("{delete}{peek}"));
    let (resolve, package) = generator::read_package(dir.path());
    let classes = recording::classes_file(&plugin_api());
    let problem = recording::generate(&world::World::new(&resolve, package), &classes)
        .expect_err("a function without a class");
    assert!(problem.contains("without a class"), "{problem}");
    assert!(problem.contains("[\"secrets.peek\"]"), "{problem}");
}

#[test]
fn ag10_a_class_of_a_function_the_contract_does_not_have_stops_the_generation() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let classes = format!(
        "{}secrets.forget withheld secret answer.ok\n",
        recording::classes_file(&plugin_api())
    );
    let problem = recording::generate(&world::World::new(&resolve, package), &classes)
        .expect_err("a class of no function");
    assert!(problem.contains("[\"secrets.forget\"]"), "{problem}");
}

#[test]
fn ag10_a_class_that_keeps_something_out_names_what_and_where() {
    let classes = recording::classes_file(&plugin_api());
    for (line, wrong, says) in [
        (
            "secrets.get",
            "secrets.get withheld secret",
            "names the parts",
        ),
        ("secrets.get", "secrets.get withheld", "needs a kind"),
        (
            "secrets.get",
            "secrets.get withheld password answer.ok",
            "the kind is one of",
        ),
        ("secrets.get", "secrets.get kept", "the class is one of"),
        (
            "secrets.get",
            "secrets.get withheld secret value",
            "starts with args. or answer",
        ),
        (
            "secrets.delete",
            "secrets.delete whole args.name",
            "names nothing more",
        ),
    ] {
        let replaced: String = classes
            .lines()
            .map(|text| match text.split_whitespace().next() == Some(line) {
                true => wrong.to_owned(),
                false => text.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let problem = recording::read_classes(&replaced).expect_err(wrong);
        assert!(problem.contains(says), "{wrong}: {problem}");
    }
    let read = recording::read_classes(&classes).unwrap_or_else(|problem| panic!("{problem}"));
    let withheld: Vec<&str> = read
        .iter()
        .filter(|(_, class)| class.class == "withheld")
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        withheld,
        [
            "clipboard.read-text",
            "clipboard.write-text",
            "command-handler.run",
            "secrets.get",
            "secrets.set"
        ]
    );
}

/// PL-1: the declarations of TypeScript of the SDK, and their copies in the template of a plugin and in the
/// examples, where the editor finds them without npm (docs/decisions/0082).
#[test]
fn ar2_pl1_the_sdk_declarations_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected = typescript::generate(&world::World::new(&resolve, package));
    check_or_update("plugin-sdk/webcyclone.d.ts", &expected);
    let folders = plugin_folders();
    assert!(
        folders.len() >= 4,
        "the template and three examples: {folders:?}"
    );
    for folder in folders {
        check_or_update(&format!("{folder}/webcyclone.d.ts"), &expected);
    }
}

/// AG-2, AG-7: the extension points that a third-party plugin uses, as data: what the methods `contract.*` of the
/// control API answer and what the pages of `docs/agent/points` are made of (`points.rs`). A text that names what an
/// agent does not see stops it with the place.
#[test]
fn ar2_ag7_the_extension_points_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected = points::generate(&world::World::new(&resolve, package))
        .unwrap_or_else(|problem| panic!("{problem}"));
    check_or_update("crates/plugin_api/src/points.rs", &expected);
}

/// AG-7: a text of a point that names the code of the core is refused with its place.
#[test]
fn ag7_a_point_whose_text_names_the_code_of_the_core_stops_the_generation() {
    let said = "  /// Shows the notification until the user closes it";
    let dir = changed_wit(
        "notifications.wit",
        said,
        "  /// See `core::NotificationStore`.\n  /// Shows the notification until the user closes it",
    );
    let (resolve, package) = generator::read_package(dir.path());
    let problem =
        points::generate(&world::World::new(&resolve, package)).expect_err("a text of the core");
    assert!(
        problem.contains("notifications.show: the text names `::`"),
        "{problem}"
    );
}

/// The folders of plugins of the repository: the template of the SDK and every example with a `plugin.toml`.
fn plugin_folders() -> Vec<String> {
    let examples = repository().join("plugins/examples");
    let entries = std::fs::read_dir(&examples).expect("plugins/examples is readable");
    let entries = entries.map(|entry| entry.expect("an entry of plugins/examples"));
    let plugins = entries.filter(|entry| entry.path().join("plugin.toml").is_file());
    let mut names: Vec<String> = plugins
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let examples = names
        .into_iter()
        .map(|name| format!("plugins/examples/{name}"));
    std::iter::once("plugin-sdk/template".to_owned())
        .chain(examples)
        .collect()
}

/// PL-2: the reader of `plugin.toml` knows every field and every contribution of the record `manifest`
/// (docs/decisions/0070, 0076).
#[test]
fn ar2_pl2_plugin_toml_and_its_reader_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let expected = manifest::generate(&resolve, package);
    check_or_update("crates/plugin_host/src/manifest/generated.rs", &expected);
}

/// The world of the engine includes the contract of the version in `crates/plugin_api/wit`: WIT has no reference
/// to a package without its version.
#[test]
fn ar2_pl1_the_versions_in_the_engine_world_match_the_wit_files() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let version = world::World::new(&resolve, package).version();
    let path = "crates/plugin_engine/wit/engine.wit";
    let text = std::fs::read_to_string(repository().join(path)).expect("the world of the engine");
    let mut expected = String::new();
    let mut references = 0;
    for (index, part) in text.split("webcyclone:plugin/").enumerate() {
        if index == 0 {
            expected.push_str(part);
            continue;
        }
        expected.push_str("webcyclone:plugin/");
        // `errors@0.3.0.{api-error}` or `plugin@0.3.0;`: the version ends at `.{` or `;`.
        let Some((name, rest)) = part.split_once('@') else {
            expected.push_str(part);
            continue;
        };
        let end = rest
            .find(".{")
            .or_else(|| rest.find(';'))
            .expect("a version ends");
        expected.push_str(&format!("{name}@{version}{}", &rest[end..]));
        references += 1;
    }
    assert!(
        references >= 2,
        "{path} includes the world and uses `api-error`"
    );
    check_or_update(path, &expected);
}

/// Compares a generated file with the one in the repository, or writes it when the update is asked for.
fn check_or_update(path: &str, expected: &str) {
    let path = repository().join(path);
    if is_update(std::env::var_os(UPDATE).as_deref()) {
        std::fs::write(&path, expected).expect("the generated file is writable");
        return;
    }
    let actual = std::fs::read_to_string(&path).unwrap_or_default();
    let difference = expected
        .lines()
        .zip(actual.lines().chain(std::iter::repeat("")))
        .enumerate()
        .find(|(_, (expected, actual))| expected != actual);
    if let Some((line, (expected, actual))) = difference {
        panic!(
            "{} does not match the WIT files, run `sh scripts/update-plugin-api.sh`\nline {}:\n  \
             expected: {expected}\n  found:    {actual}",
            path.display(),
            line + 1
        );
    }
    assert_eq!(
        expected,
        actual,
        "{}: only the ends of the files differ",
        path.display()
    );
}

/// The root of the repository.
fn repository() -> PathBuf {
    let crates = plugin_api()
        .parent()
        .expect("crates/plugin_api is in crates")
        .to_owned();
    crates.parent().expect("crates is in the root").to_owned()
}

#[test]
fn ar2_the_check_becomes_an_update_only_on_purpose() {
    assert!(is_update(Some(OsStr::new("1"))));
    for value in ["", "0", "no", "false", "true", "11", " 1"] {
        assert!(!is_update(Some(OsStr::new(value))), "`{value}`");
    }
    assert!(!is_update(None));
}

/// A version without a description cannot be released: whoever wrote a plugin has to know what to do.
#[test]
fn pl4_the_changelog_begins_with_the_version_of_the_package() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let version = resolve.packages[package].name.version.as_ref().unwrap();
    let path = plugin_api().join("CHANGELOG.md");
    let changelog = std::fs::read_to_string(&path).expect("the changelog is readable");
    let first = changelog.lines().find(|line| line.starts_with("## "));
    let first = first.expect("the changelog has versions");
    let expected = format!("## {version} ");
    assert!(
        first.starts_with(&expected),
        "{}: the first version is `{first}`, expected `{expected}…`",
        path.display()
    );
    assert!(
        changelog.contains("### Ломает"),
        "what breaks, and how to migrate"
    );
}

/// The unit of positions is one: no function of the API speaks of offsets or bytes of a text.
#[test]
fn ed7_the_only_positions_are_the_ones_of_the_interface_text() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let mut positions = 0;
    for (name, &id) in &resolve.packages[package].interfaces {
        for &ty in resolve.interfaces[id].types.values() {
            let TypeDefKind::Record(record) = &resolve.types[ty].kind else {
                continue;
            };
            for field in &record.fields {
                let is_place = ["offset", "column", "line", "character", "byte"]
                    .iter()
                    .any(|word| field.name.split('-').any(|part| part == *word));
                if is_place {
                    assert_eq!(name, "text", "{}", field.name);
                    positions += 1;
                }
            }
        }
    }
    assert_eq!(positions, 2, "a line and a character");
}

/// AR-4, AG-6: the core never waits for a plugin, and a plugin has a way to say what went wrong.
#[test]
fn ar4_every_handler_is_async_and_returns_a_structured_error() {
    let (resolve, package) = generator::read_package(&plugin_api().join("wit"));
    let world = resolve.packages[package].worlds["plugin"];
    let mut handlers = 0;
    for item in resolve.worlds[world].exports.values() {
        let WorldItem::Interface { id, .. } = item else {
            panic!("the world exports only interfaces");
        };
        for (name, function) in &resolve.interfaces[*id].functions {
            assert!(function.kind.is_async(), "`{name}` must be an async func");
            assert!(
                returns_api_error(&resolve, function.result.as_ref()),
                "`{name}` must return result<…, api-error>"
            );
            handlers += 1;
        }
    }
    assert!(handlers > 0, "the world has handlers");
}

fn returns_api_error(resolve: &Resolve, result: Option<&Type>) -> bool {
    let Some(Type::Id(id)) = result else {
        return false;
    };
    let TypeDefKind::Result(result) = &resolve.types[*id].kind else {
        return false;
    };
    let Some(Type::Id(error)) = &result.err else {
        return false;
    };
    resolve.types[*error].name.as_deref() == Some("api-error")
}

/// The generator itself.
mod generation {
    use super::*;

    fn generate(wit: &str) -> Result<String, String> {
        let mut resolve = Resolve::default();
        let package = resolve.push_str("test.wit", wit).expect("valid WIT");
        generator::generate(&resolve, package).map_err(|problem| problem.to_string())
    }

    #[test]
    fn ar2_records_enums_and_variants_become_rust_types_with_the_docs() {
        let source = generate(
            "package a:b@1.2.3;
            interface shapes {
              /// A point.
              record point { x-axis: s32, label: option<string> }
              record cell { row: u32, side: side }
              record block { first: cell, last: cell }
              record weight { grams: f64 }
              enum side { left, right }
              variant shape { empty, dot(point), line(list<point>), heavy(weight) }
            }",
        )
        .unwrap();
        for expected in [
            "pub const VERSION: &str = \"1.2.3\";",
            "    /// A point.\n    #[derive(Clone, Debug, PartialEq, Eq)]\n    pub struct Point {",
            "        pub x_axis: i32,\n        pub label: Option<String>,",
            // What is nothing but numbers can be copied, compared and be a key.
            "Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]\n    pub struct Cell {",
            "Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]\n    pub struct Block {",
            // A float has no `Eq`, neither has what contains it.
            "    #[derive(Clone, Debug, PartialEq)]\n    pub struct Weight {",
            "    #[derive(Clone, Debug, PartialEq)]\n    pub enum Shape {",
            "Hash)]\n    pub enum Side {\n        Left,\n        Right,\n    }",
            "        Empty,\n        Dot(Point),\n        Line(Vec<Point>),\n        Heavy(Weight),",
        ] {
            assert!(source.contains(expected), "no `{expected}` in:\n{source}");
        }
    }

    #[test]
    fn ar2_functions_become_object_safe_traits_and_async_ones_return_a_future() {
        let source = generate(
            "package a:b@0.1.0;
            interface types { record failure { code: string } }
            interface only-types { use types.{failure}; record wrap { inner: failure } }
            interface disk {
              use types.{failure};
              size: func() -> u64;
              flush: func();
              read: async func(file-name: string) -> result<list<u8>, failure>;
              sync: async func();
            }
            world w { import types; import disk; export only-types; }",
        )
        .unwrap();
        for expected in [
            "    pub trait Disk: Send + Sync + 'static {",
            "fn size(&self) -> u64;",
            "fn flush(&self);",
            "fn read(\n            &self,\n            file_name: String,\n        ) -> crate::BoxFuture<'_, Result<Vec<u8>, super::types::Failure>>;",
            "fn sync(&self) -> crate::BoxFuture<'_, ()>;",
            "pub inner: super::types::Failure,",
            "    pub struct Imports {\n        pub disk: Arc<dyn super::disk::Disk>,\n    }",
            // An interface without functions has nothing to implement.
            "    pub struct Exports {}",
        ] {
            assert!(source.contains(expected), "no `{expected}` in:\n{source}");
        }
    }

    #[test]
    fn ar2_constructs_the_generator_does_not_know_are_rejected() {
        for (wit, expected) in [
            ("resource r;", "i.r: a type that is resource"),
            ("flags f { a, b }", "i.f: a type that is flags"),
            ("f: func() -> tuple<u8, u8>;", "i.f: a type that is tuple"),
            (
                "f: async func() -> stream<u8>;",
                "i.f: a type that is stream",
            ),
            ("type name = string;", "i.name: a type that is type"),
        ] {
            let wit = format!("package a:b@0.1.0; interface i {{ {wit} }}");
            let problem = generate(&wit).unwrap_err();
            assert!(problem.starts_with(expected), "{problem}");
        }
        let problem = generate("package a:b@0.1.0; world w { import f: func(); }").unwrap_err();
        assert!(problem.starts_with("world w: `f`"), "{problem}");
    }
}
