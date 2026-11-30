//! AR-3 (docs/decisions/0050, 0051, 0052): a built-in plugin that draws views of its own has GPUI only in its
//! module `views`; the rest of it — the manifest, the handlers, the state — is the same as in a plugin without
//! views. The dependency rules see the crate, not its modules, so this looks at the code.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::workspace;

/// Where a file that names GPUI is outside of a module `views`, as `file:line: text`. A module `views` is a
/// file `views.rs` or a directory `views`, anywhere under `src`; `webcyclone_view_api` may be named anywhere:
/// the plugin gives its factories with its record.
fn gpui_outside_of_views(source: &str, file: &Path) -> Vec<String> {
    let in_views = file
        .components()
        .any(|part| part.as_os_str() == "views" || part.as_os_str() == "views.rs");
    if in_views {
        return Vec::new();
    }
    let lines = source.lines().enumerate();
    let code = lines.filter(|(_, line)| !line.trim_start().starts_with("//"));
    let found = code.filter(|(_, line)| names_gpui(line));
    found
        .map(|(number, line)| format!("{}:{}: `{}`", file.display(), number + 1, line.trim()))
        .collect()
}

/// Whether a line names a crate of GPUI: `gpui`, `gpui_kit`, `gpui_component` and the like, as a path.
fn names_gpui(line: &str) -> bool {
    line.match_indices("gpui").any(|(at, _)| {
        let before = line[..at].chars().next_back();
        let after = &line[at + "gpui".len()..];
        let starts = before.is_none_or(|before| !before.is_alphanumeric() && before != '_');
        starts && (after.starts_with('_') || after.starts_with("::"))
    })
}

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The violations in the sources of the crates in `directory`, each crate in a directory of its own with `src`.
fn violations_in(directory: &Path, root: &Path) -> (usize, Vec<String>) {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let source = entry.unwrap().path().join("src");
        if source.is_dir() {
            sources(&source, &mut files);
        }
    }
    let mut found = Vec::new();
    for file in &files {
        let source = fs::read_to_string(file).unwrap();
        let relative = file.strip_prefix(root).unwrap().join("");
        let relative = relative.strip_prefix("crates/builtin").unwrap_or(&relative);
        found.extend(gpui_outside_of_views(&source, relative));
    }
    (files.len(), found)
}

#[test]
fn ar3_a_built_in_plugin_has_gpui_only_in_its_module_views() {
    let root = workspace::root();
    let (files, found) = violations_in(&root.join("crates/builtin"), &root);
    assert!(
        files > 10,
        "{files} files of the built-in plugins are looked at"
    );
    assert!(
        found.is_empty(),
        "GPUI outside of a module `views`:\n{}",
        found.join("\n")
    );
}

/// The sample of a plugin with views keeps the rule: GPUI in `views.rs`, none in the rest.
#[test]
fn ar3_the_sample_with_views_keeps_gpui_in_its_module_views() {
    let pad = workspace::root().join("crates/app/tests/plugin_api/pad");
    let views = fs::read_to_string(pad.join("views.rs")).unwrap();
    assert!(views.lines().any(names_gpui), "the sample draws with GPUI");
    let plugin = fs::read_to_string(pad.join("mod.rs")).unwrap();
    assert_eq!(
        gpui_outside_of_views(&plugin, Path::new("pad/src/lib.rs")),
        Vec::<String>::new()
    );
}

/// What the test sees and what it does not.
#[test]
fn ar3_gpui_is_seen_outside_of_views_in_any_form() {
    let source = "use gpui_kit::{App, Window};\n// gpui_kit in a comment\nuse webcyclone_view_api::NativeViews;\n\
        fn f(cx: &mut gpui::App) {}\nlet c = gpui_component::theme::Theme::global(cx);\n\
        let mygpui_kit = 1;\nlet text = \"the GPUI of the core\";\n";
    let lib = Path::new("git/src/lib.rs");
    assert_eq!(
        gpui_outside_of_views(source, lib),
        [
            "git/src/lib.rs:1: `use gpui_kit::{App, Window};`",
            "git/src/lib.rs:4: `fn f(cx: &mut gpui::App) {}`",
            "git/src/lib.rs:5: `let c = gpui_component::theme::Theme::global(cx);`",
        ]
    );
    for allowed in [
        "git/src/views.rs",
        "git/src/views/log.rs",
        "git/src/views/mod.rs",
    ] {
        let found = gpui_outside_of_views(source, Path::new(allowed));
        assert!(found.is_empty(), "{allowed}: {found:?}");
    }
    let elsewhere = gpui_outside_of_views(source, Path::new("git/src/viewsx.rs"));
    assert_eq!(elsewhere.len(), 3, "{elsewhere:?}");
}
