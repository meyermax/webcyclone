//! Step 7 with the real `tsc --lsp` 7.0.2 of a trusted project in the application, the keys of the default
//! keymap: the places of names, usages in a file that is not open, rename in several files and undo, the
//! quick fix with an import, Optimize Imports, the diagnostics after the emoji, the formatting of the
//! server (NAV-3, NAV-4, NAV-5, ED-6); Prettier of the project (ED-6); the acceptance scenario of the
//! stage: double Shift, a symbol, Find Usages, Rename, Save All, and `tsc` builds the project (NAV-6).
//!
//! The packages are downloaded by the service `downloads` with their checksums into the temporary
//! directory of the target. Without the network the tests say so and pass; Prettier needs `node` too.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use gpui_kit::{
    Role, TestAppContext,
    component::input::Undo,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Curl, NetworkDownloads, Registry, TrustLevel,
    api::{
        diagnostics::Severity,
        downloads::{Download, DownloadContent, Downloads as _},
        text::{Position, Range},
    },
    testing::{plugin, wait},
};
use webcyclone_editor::{
    FIND_USAGES, FIND_WINDOW, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION, GO_TO_TYPE_DECLARATION,
    OPTIMIZE_IMPORTS, REFORMAT, RENAME, SHOW_INTENTIONS, TOGGLE_FIND,
};

use webcyclone_ui::navigation::{self, BACK, FILE_STRUCTURE, FILE_STRUCTURE_ID, TOGGLE_STRUCTURE};
use webcyclone_ui::search as navigation_keys;
use webcyclone_ui::{commands::context_keys, key_contexts};

use crate::window::Running;

/// Prettier of the projects of the tests: the latest version of npm on 2026-11-26.
const PRETTIER: &str = "3.10.1";
const PRETTIER_URL: &str = "https://registry.npmjs.org/prettier/-/prettier-3.10.1.tgz";
/// `dist.integrity` of the version in the registry.
const PRETTIER_SHA512: &str =
    "70vp3ZUYoPlFbF9uiTdXHUUCGEIp7d4+6p+8DYbkm2jP7x/3i/paXVF6dopSI3zd/CEitrZN1rc4i85xWmmXlg==";

pub(crate) const CONFIG: &str = r#"{"compilerOptions": {"strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler", "noEmit": true}, "include": ["src"]}"#;
const A: &str = "src/a.ts";
const B: &str = "src/b.ts";
/// Never opened: the core edits it on the disk.
const C: &str = "src/c.ts";
const A_TEXT: &str = "// Модуль с кириллицей и эмодзи 😀\n\
/** Приветствует. */\n\
export function приветствовать(имя: string): string {\n\
\u{20}\u{20}return `😀 привет, ${имя}!`;\n\
}\n\
export const приветствие = \"привет\";\n\
export interface Фигура { площадь(): number }\n\
export class Круг implements Фигура { площадь() { return 3; } }\n";
const B_TEXT: &str = "import { приветствовать, Круг } from \"./a\";\n\
import { Фигура } from \"./a\";\n\
const s = \"👩‍👩‍👧 семья\"; const фигура: Фигура = new Круг();\n\
console.log(\"😀\", приветствовать(s), приветствие, фигура);\n";
const C_TEXT: &str = "import { приветствовать } from \"./a\";\n\
export const ещё = приветствовать(\"ещё 😀\");\n";

/// A package of npm in the cache of the tests; `None` without the network, if that is said
/// (`support::OFFLINE`).
fn download(id: &str, url: String, sha512: &str) -> Option<PathBuf> {
    let registry = Registry::new();
    let download = Download {
        id: id.into(),
        url,
        sha512: sha512.into(),
        content: DownloadContent::TarGz,
    };
    registry
        .register(plugin("cache", vec![download.into()]), TrustLevel::BuiltIn)
        .unwrap();
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lsp-downloads");
    let downloads = NetworkDownloads::new(registry, Some(cache), Arc::new(Curl::new(None)));
    match wait(downloads.fetch(id.into())) {
        Ok(directory) => Some(Path::new(&directory).join("package")),
        Err(error) if error.code == "downloads.failed" => {
            crate::support::cannot_download(id, &error);
            None
        }
        Err(error) => panic!("{error}"),
    }
}

pub(crate) fn typescript() -> Option<PathBuf> {
    let url = lsp::package_url()?;
    download("cache.typescript", url, lsp::package_sha512()?)
}

/// The program `tsc` of the package.
fn tsc(package: &Path) -> PathBuf {
    package.join("lib").join(lsp::EXECUTABLE)
}

/// A trusted project with TypeScript 7 in `node_modules` and the files; the server says hello.
fn project(
    files: &[(&str, &str)],
    prettier: Option<&Path>,
    open: &str,
    cx: &TestAppContext,
) -> Option<Running> {
    let running = started(files, prettier, cx)?;
    running.open_file(open);
    let ready = format!("TypeScript {}", lsp::PINNED);
    running.wait_until("the server says hello", |running| {
        running.status().contains(&ready)
    });
    Some(running)
}

/// The project with nothing open.
fn started(
    files: &[(&str, &str)],
    prettier: Option<&Path>,
    cx: &TestAppContext,
) -> Option<Running> {
    let package = typescript()?;
    let mut all = vec![("tsconfig.json", CONFIG)];
    all.extend_from_slice(files);
    let prettier = prettier.map(Path::to_owned);
    let before = move |root: &Path, config: &Path| {
        put_typescript(root, config, &package);
        if let Some(prettier) = &prettier {
            std::os::unix::fs::symlink(prettier, root.join("node_modules/prettier")).unwrap();
        }
    };
    let running = Running::start(&all, before, crate::window::built_in, cx);
    running.cx.borrow().executor().allow_parking();
    running.wait_until("the trust is read", |running| {
        running.app.trust.is_trusted()
    });
    Some(running)
}

/// The package of the server in `node_modules` of the project, which the configuration trusts. The
/// project has `node_modules/typescript/package.json` of the pinned version.
pub(crate) fn put_typescript(root: &Path, config: &Path, package: &Path) {
    let native = root.join(format!(
        "node_modules/@typescript/typescript-{}",
        lsp::platform().unwrap()
    ));
    std::fs::create_dir_all(native.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(package, native).unwrap();
    let version = format!(
        "{{\"name\": \"typescript\", \"version\": \"{}\"}}",
        lsp::PINNED
    );
    let manifest = root.join("node_modules/typescript/package.json");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(manifest, version).unwrap();
    let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
    std::fs::write(config.join("trusted-projects.toml"), text).unwrap();
}

/// The line of the caret of a document, once it is open.
fn line(running: &Running, path: &str) -> Option<String> {
    let open = running.read(|cx| running.app.tabs.read(cx).document(path).is_some());
    open.then(|| running.caret_line(path).0)
}

fn press(running: &Running, command: &str) {
    running.press(&running.shortcut(command));
}

fn note(running: &Running, path: &str) -> Option<String> {
    let assist = running.assist(path);
    running.read(|cx| assist.read(cx).note())
}

fn pick(running: &Running, path: &str) -> Vec<String> {
    let assist = running.assist(path);
    running.read(|cx| assist.read(cx).pick_rows())
}

#[cfg(unix)]
#[gpui_kit::test]
fn nav5_nav3_nav4_the_real_server_diagnoses_navigates_fixes_and_renames(cx: &mut TestAppContext) {
    let Some(running) = project(&[(A, A_TEXT), (B, B_TEXT), (C, C_TEXT)], None, B, cx) else {
        return;
    };
    // NAV-5: what is wrong, after the emoji of the line, in UTF-16.
    let assist = running.assist(B);
    let problems = || running.read(|cx| assist.read(cx).marked_problems());
    running.wait_with_the_clock("the diagnostics", |_| !problems().is_empty());
    let unknown = problems()
        .into_iter()
        .find(|(_, _, message)| message.contains("приветствие"));
    let (at, severity, _) = unknown.expect("Cannot find name 'приветствие'");
    assert_eq!(
        (at, severity),
        (
            Range::new(Position::new(3, 37), Position::new(3, 48)),
            Severity::Error
        )
    );

    // NAV-3: the declaration in another file, the implementation of an interface.
    running.caret_after(B, "\"😀\", прив");
    press(&running, GO_TO_DECLARATION);
    running.wait_until("the declaration", |running| {
        line(running, A).is_some_and(|line| line.starts_with("export function приветствовать"))
    });
    assert_eq!(running.caret_line(A).1, 16, "the start of the name");
    running.open_file(B);
    running.caret_after(B, "const фигура: Фиг");
    press(&running, GO_TO_IMPLEMENTATION);
    running.wait_until("the implementation", |running| {
        line(running, A).is_some_and(|line| line.starts_with("export class Круг"))
    });

    // Find Usages: also in the file that is not open.
    running.open_file(B);
    running.caret_after(B, "\"😀\", прив");
    press(&running, FIND_USAGES);
    running.wait_until("the usages", |running| {
        running
            .rows(FIND_WINDOW)
            .is_some_and(|rows| !rows.is_empty())
    });
    let rows = running.rows(FIND_WINDOW).unwrap();
    // Without the declaration in `a.ts` (docs/decisions/0037); the lines of `import` are usages.
    assert_eq!(rows[0], "4 usages of приветствовать in 2 files", "{rows:?}");
    assert!(!rows.iter().any(|row| row == "src/a.ts"), "{rows:?}");
    assert_eq!(
        running.tree(FIND_WINDOW, Some("file:src/b.ts")),
        [
            "import { приветствовать, Круг } from \"./a\";",
            "console.log(\"😀\", приветствовать(s), приветствие, фигура);",
        ]
    );
    // The lines of the file that is not open come from the disk (the drawing: `tools.rs`).
    assert_eq!(
        running.tree(FIND_WINDOW, Some("file:src/c.ts")),
        [
            "import { приветствовать } from \"./a\";",
            "export const ещё = приветствовать(\"ещё 😀\");",
        ]
    );

    // NAV-4: the quick fix of the unknown name imports it.
    running.open_file(B);
    running.caret_after(B, "(s), прив");
    press(&running, SHOW_INTENTIONS);
    running.wait_until("the actions", |running| !pick(running, B).is_empty());
    let actions = pick(&running, B);
    assert!(actions[0].contains("import from \"./a\""), "{actions:?}");
    running.press("enter");
    running.wait_until("the import", |running| {
        running
            .text(B)
            .starts_with("import { приветствовать, Круг, приветствие }")
    });

    // Optimize Imports: one import, in order.
    press(&running, OPTIMIZE_IMPORTS);
    running.wait_until("the imports in order", |running| {
        !running.text(B).contains("import { Фигура }")
    });
    let imports: Vec<String> = running
        .text(B)
        .lines()
        .filter(|line| line.starts_with("import"))
        .map(str::to_owned)
        .collect();
    assert_eq!(imports.len(), 1, "{imports:?}");

    // Rename in every file, the one that is not open too; one undo takes back the edits of a document.
    running.caret_after(B, "(\"😀\", прив");
    press(&running, RENAME);
    let value = || running.read(|cx| assist.read(cx).rename_value(cx));
    running.wait_until("the field", |_| value().is_some());
    assert_eq!(value().as_deref(), Some("приветствовать"));
    running.type_text("здороваться");
    running.press("enter");
    running.wait_until("the new name", |running| {
        running.file(C).contains("здороваться")
    });
    assert!(
        running.text(A).contains("export function здороваться"),
        "{}",
        running.text(A)
    );
    assert!(
        !running.text(B).contains("приветствовать"),
        "{}",
        running.text(B)
    );
    assert_eq!(
        running.file(C),
        C_TEXT.replace("приветствовать", "здороваться")
    );
    let renamed = running.text(B);
    running.update(|window, cx| window.dispatch_action(Box::new(Undo), cx));
    running.settle();
    assert!(running.text(B).contains("приветствовать"), "undo");
    running.update(|window, cx| {
        window.dispatch_action(Box::new(gpui_kit::component::input::Redo), cx)
    });
    running.settle();
    assert_eq!(running.text(B), renamed);
    wait(running.app.processes.quit());
}

/// ED-6: the server formats with the indentation of the document; one step of undo.
#[cfg(unix)]
#[gpui_kit::test]
fn ed6_the_real_server_formats_the_document(cx: &mut TestAppContext) {
    let messy = "export const   d=1;\nexport function f( a:number ){return a}\n";
    let Some(running) = project(&[("src/d.ts", messy)], None, "src/d.ts", cx) else {
        return;
    };
    running.caret_after("src/d.ts", "export function f");
    press(&running, REFORMAT);
    running.wait_until("the formatting", |running| {
        running.text("src/d.ts") != messy
    });
    assert_eq!(
        running.text("src/d.ts"),
        "export const d = 1;\nexport function f(a: number) { return a }\n"
    );
    assert_eq!(
        running.caret_line("src/d.ts").0,
        "export function f(a: number) { return a }"
    );
    wait(running.app.processes.quit());
}

/// ED-6: Prettier of a trusted project formats first, in its own style, run by `node`.
#[cfg(unix)]
#[gpui_kit::test]
fn ed6_prettier_of_the_project_formats(cx: &mut TestAppContext) {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("SKIPPED: there is no node to run Prettier");
        return;
    }
    let Some(prettier) = download("cache.prettier", PRETTIER_URL.into(), PRETTIER_SHA512) else {
        return;
    };
    let messy = "export const   d='😀 привет'\n";
    let Some(running) = project(&[("src/d.ts", messy)], Some(&prettier), "src/d.ts", cx) else {
        return;
    };
    press(&running, REFORMAT);
    running.wait_until("Prettier", |running| running.text("src/d.ts") != messy);
    assert_eq!(
        running.text("src/d.ts"),
        "export const d = \"😀 привет\";\n"
    );

    // Its error is said, the server does not format instead.
    running.type_text("const = ;");
    let broken = running.text("src/d.ts");
    press(&running, REFORMAT);
    running.wait_until("the error", |running| note(running, "src/d.ts").is_some());
    let said = note(&running, "src/d.ts").unwrap();
    assert!(said.contains("Prettier"), "{said}");
    assert_eq!(running.text("src/d.ts"), broken);
    eprintln!("Prettier {PRETTIER}: formatted, and its error was said");
    wait(running.app.processes.quit());
}

/// The acceptance scenario of the stage (criterion 2), by the keys of the default keymap only, from a project
/// where nothing is open: `webcyclone <directory>` → double Shift → the name of a symbol of a file that is not
/// open → Enter → Find Usages, where the first usage is selected → the arrows to a usage in another file →
/// Enter → Rename, refused on a keyword and for a name that is not one → a Cyrillic name → Save All. The files
/// on the disk are checked and `tsc` builds the project; then undo takes the rename back in every file, the
/// unopened one too, and Save All writes that.
#[cfg(unix)]
#[gpui_kit::test]
fn nav6_nav3_nav4_the_acceptance_scenario_of_the_stage(cx: &mut TestAppContext) {
    let fixed_b = B_TEXT.replace(
        "import { приветствовать, Круг }",
        "import { приветствовать, приветствие, Круг }",
    );
    let files = [(A, A_TEXT), (B, fixed_b.as_str()), (C, C_TEXT)];
    let Some(running) = started(&files, None, cx) else {
        return;
    };
    let nothing_open = running.read(|cx| running.app.tabs.read(cx).documents().is_empty());
    assert!(nothing_open, "the scenario starts with no document open");
    let rows_of_palette = |running: &Running| {
        running.update(|window, _| {
            let rows = window.find_all_by_role(Role::ListBoxOption);
            rows.iter()
                .filter_map(|row| row.label().map(str::to_owned))
                .collect::<Vec<_>>()
        })
    };

    // Double Shift: Search Everywhere; the name of a symbol; Enter opens its place.
    assert_eq!(
        running.shortcut(navigation_keys::SEARCH_EVERYWHERE),
        "shift shift"
    );
    running.tap_twice("shift");
    running.type_text("приветствовать");
    running.wait_until("the symbol", |running| {
        rows_of_palette(running)
            .iter()
            .any(|row| row.starts_with("приветствовать"))
    });
    running.press("enter");
    running.wait_until("the place of the symbol", |running| {
        line(running, A).is_some_and(|line| line.starts_with("export function приветствовать"))
    });

    // Find Usages selects the first usage; the arrows go to the one in another file, Enter opens it.
    press(&running, FIND_USAGES);
    running.wait_until("the usages", |running| {
        running.selected_row(FIND_WINDOW).is_some()
    });
    let rows = running.rows(FIND_WINDOW).unwrap();
    let selected = running.selected_row(FIND_WINDOW).unwrap();
    let first = rows.iter().position(|row| *row == selected).unwrap();
    assert!(
        first > 0 && !rows[first].starts_with("src/"),
        "a usage is selected: {selected:?} in {rows:?}"
    );
    let usage = rows.iter().position(|row| row.starts_with("console.log("));
    let usage = usage.unwrap_or_else(|| panic!("{rows:?}"));
    for _ in first..usage {
        running.press("down");
    }
    assert_eq!(running.selected_row(FIND_WINDOW), Some(rows[usage].clone()));
    running.press("enter");
    running.wait_until("the usage", |running| {
        line(running, B).is_some_and(|line| line.starts_with("console.log("))
    });
    let on_disk = |running: &Running| [A, B, C].map(|path| running.file(path));
    let before = on_disk(&running);

    // Rename on a keyword: the server refuses, and nothing changes.
    running.press("cmd-up");
    press(&running, RENAME);
    running.wait_until("the refusal", |running| note(running, B).is_some());
    running.press("escape");
    let assist = running.assist(B);
    let value = || running.read(|cx| assist.read(cx).rename_value(cx));
    assert_eq!(value(), None, "no field for a keyword");

    // Back to the usage by the window Find, where it is still selected.
    press(&running, TOGGLE_FIND);
    running.press("enter");
    running.wait_until("the usage again", |running| {
        line(running, B).is_some_and(|line| line.starts_with("console.log("))
    });
    // A name that is not one: the field says so, nothing is renamed.
    press(&running, RENAME);
    running.wait_until("the field", |_| value().is_some());
    press(&running, "editor.select-all");
    running.type_text("1 x");
    running.press("enter");
    running.wait_until("the refusal of the name", |running| {
        note(running, B).is_some_and(|said| said.contains("is not a name"))
    });
    running.press("escape");
    assert_eq!(on_disk(&running), before);
    assert_eq!(running.text(B), fixed_b, "the document is as it was");

    // A Cyrillic name.
    press(&running, RENAME);
    running.wait_until("the field", |_| value().is_some());
    running.type_text("здороваться");
    running.press("enter");
    running.wait_until("the new name", |running| {
        running.file(C).contains("здороваться")
    });
    // The window Find does not show the old places as new ones.
    running.wait_until("the usages are outdated", |running| {
        let rows = running.rows(FIND_WINDOW).unwrap_or_default();
        rows.first()
            .is_some_and(|summary| summary.contains("outdated"))
    });

    // Save All; the disk; the build.
    press(&running, "editor.save-all");
    running.wait_until("saved", |running| {
        running.file(A).contains("export function здороваться")
    });
    assert!(
        running
            .file(B)
            .contains("console.log(\"😀\", здороваться(s)"),
        "{}",
        running.file(B)
    );
    assert_eq!(
        running.file(C),
        C_TEXT.replace("приветствовать", "здороваться")
    );
    let closed = running.read(|cx| running.app.tabs.read(cx).document(C).is_none());
    assert!(
        closed,
        "the file of the usage that was not chosen is not opened"
    );
    let package = typescript().unwrap();
    let build = || {
        let built = Command::new(tsc(&package))
            .args(["-p", running.root.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}{}",
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr)
        );
    };
    build();

    // Undo takes the rename back in every file, the one that is not open too; Save All writes it.
    press(&running, "editor.undo");
    running.wait_until("the old name everywhere", |running| {
        running.text(A).contains("export function приветствовать") && running.file(C) == C_TEXT
    });
    assert_eq!(running.text(B), fixed_b);
    press(&running, "editor.save-all");
    running.wait_until("saved again", |running| on_disk(running) == before);
    build();
    wait(running.app.processes.quit());
}

/// The symbols and the usages before a file is open, in a monorepo of ten packages: the plugin starts the
/// server and gives it a file of every `tsconfig.json` (crates/plugin_api/GUIDE.md). The time it
/// takes is written down for the report.
#[cfg(unix)]
#[gpui_kit::test]
fn nav6_nav3_the_symbols_of_a_monorepo_before_a_file_is_open(cx: &mut TestAppContext) {
    let packages: Vec<(String, String, String)> = (0..10)
        .map(|number| {
            let config = format!("packages/пакет{number}/tsconfig.json");
            let source = format!("packages/пакет{number}/src/index.ts");
            let text = format!(
                "// 😀\nexport function функция{number}(): number {{ return {number}; }}\n"
            );
            (config, source, text)
        })
        .collect();
    let package_config = r#"{"compilerOptions": {"strict": true, "module": "esnext", "moduleResolution": "bundler", "noEmit": true}, "include": ["src"]}"#;
    let mut files: Vec<(&str, &str)> = Vec::new();
    for (config, source, text) in &packages {
        files.push((config.as_str(), package_config));
        files.push((source.as_str(), text.as_str()));
    }
    let Some(running) = started(&files, None, cx) else {
        return;
    };
    let since = std::time::Instant::now();
    running.tap_twice("shift");
    running.type_text("функция7");
    running.wait_until("the symbol of the eighth package", |running| {
        let found = running.update(|window, _| {
            let rows = window.find_all_by_role(gpui_kit::Role::ListBoxOption);
            rows.iter()
                .filter_map(|row| row.label().map(str::to_owned))
                .collect::<Vec<_>>()
        });
        found.iter().any(|row| row.starts_with("функция7"))
    });
    eprintln!(
        "ten packages, nothing open: the server started and the symbol found in {} ms",
        since.elapsed().as_millis()
    );
    running.press("enter");
    running.wait_until("its place", |running| {
        line(running, "packages/пакет7/src/index.ts").is_some_and(|line| line.contains("функция7"))
    });
    wait(running.app.processes.quit());
}

const MENU: &str = "src/menu.ts";
/// A string with an emoji before a name on its line: the columns are UTF-16.
const MENU_TEXT: &str = "const привет = \"👋 мир\"; export class Меню {\n\
\u{20}\u{20}открыть() {\n\
\u{20}\u{20}\u{20}\u{20}const items = [привет];\n\
\u{20}\u{20}\u{20}\u{20}function вложенная() { return items; }\n\
\u{20}\u{20}\u{20}\u{20}return вложенная();\n\
\u{20}\u{20}}\n\
\u{20}\u{20}close() {}\n\
}\n\
export function main() { new Меню().открыть(); }\n\
export interface Вид { имя: string }\n";

/// The rows of a palette with their depth.
type Rows = Vec<(usize, String)>;

/// The rows of File Structure, and the highlighted one.
fn file_structure(running: &Running) -> Option<(Rows, Option<String>)> {
    let palette = running.read(|cx| navigation::inspect::palette(&running.app.main_window, cx))?;
    let rows = palette.rows.into_iter().map(|row| (row.depth, row.label));
    let highlighted = running.update(|window, _| {
        let rows = window
            .within(FILE_STRUCTURE_ID)
            .find_all_by_role(Role::ListBoxOption);
        let row = rows.into_iter().find(|row| row.selected() == Some(true))?;
        Some(row.label()?.to_owned())
    });
    Some((rows.collect(), highlighted))
}

fn structure(running: &Running) -> navigation::inspect::StructureState {
    running
        .read(navigation::inspect::structure)
        .expect("the plugin navigation is there")
}

/// File Structure and the window Structure of step 9 with the symbols of the real server (NAV-6, NAV-7,
/// UI-2): the scenario of `docs/plans/stage-2/report-step-9.md`.
#[cfg(unix)]
#[gpui_kit::test]
fn nav6_nav7_file_structure_and_structure_with_the_real_server(cx: &mut TestAppContext) {
    let Some(running) = project(&[(MENU, MENU_TEXT)], None, MENU, cx) else {
        return;
    };
    running.caret_after(MENU, "const it");
    let before = running.caret_line(MENU);
    assert_eq!(before, ("    const items = [привет];".to_owned(), 12));

    // File Structure: the tree of the server, flat with its depth, on the symbol with the caret.
    press(&running, FILE_STRUCTURE);
    running.wait_until("the structure", |running| {
        file_structure(running).is_some_and(|(rows, _)| !rows.is_empty())
    });
    let all = [
        (0, "привет"),
        (0, "Меню"),
        (1, "открыть"),
        (2, "items"),
        (2, "вложенная"),
        (1, "close"),
        (0, "main"),
        (0, "Вид"),
        (1, "имя"),
    ];
    let all: Vec<_> = all.map(|(depth, name)| (depth, name.to_owned())).to_vec();
    assert_eq!(
        file_structure(&running),
        Some((all, Some("items".to_owned())))
    );
    // A part of a name: what has it, with its parents; Enter goes to the start of the name, after the
    // emoji of the line.
    running.type_text("влож");
    let found = [(0, "Меню"), (1, "открыть"), (2, "вложенная")];
    let found: Vec<_> = found.map(|(depth, name)| (depth, name.to_owned())).to_vec();
    assert_eq!(file_structure(&running).unwrap().0, found);
    running.press("cmd-a");
    running.type_text("Мен");
    assert_eq!(
        file_structure(&running).unwrap().0,
        [(0, "Меню".to_owned())]
    );
    running.press("enter");
    assert_eq!(file_structure(&running), None);
    let class = "const привет = \"👋 мир\"; export class Меню {";
    let name = class.find("Меню").unwrap();
    assert_eq!(
        running.caret_line(MENU),
        (class.to_owned(), class[..name].chars().count())
    );
    press(&running, BACK);
    assert_eq!(running.caret_line(MENU), before, "back");

    // The window Structure: the same symbols, the one with the caret marked; a new method comes after
    // the pause and the answer of the server.
    press(&running, TOGGLE_STRUCTURE);
    running.wait_until("the window", |running| {
        !structure(running).symbols.is_empty()
    });
    let state = structure(&running);
    assert_eq!(state.path.as_deref(), Some(MENU));
    assert_eq!(
        state.symbols,
        [
            "привет",
            "Меню",
            " открыть",
            "  items",
            "  вложенная",
            " close",
            "main",
            "Вид",
            " имя"
        ]
    );
    assert_eq!(state.with_caret.as_deref(), Some("items"));
    running.open_file(MENU);
    running.caret_after(MENU, "close() {}");
    running.type_text(" новый() {}");
    running.wait_with_the_clock("the new method", |running| {
        structure(running).symbols.contains(&" новый".to_owned())
    });
    running.caret_after(MENU, "clo");
    running.wait_with_the_clock("the caret in close", |running| {
        structure(running).with_caret.as_deref() == Some("close")
    });
    // A double click in the window goes to the symbol.
    running.click_row(navigation::STRUCTURE, "main", 2);
    assert_eq!(
        running.caret_line(MENU),
        (
            "export function main() { new Меню().открыть(); }".to_owned(),
            16
        )
    );
}

const SHAPES: &str = "src/фигуры.ts";
const SHAPES_TEXT: &str = "export interface Фигура {\n  площадь(): number;\n  имя: string;\n}\n\
export class Круг implements Фигура {\n  площадь() { return 3; }\n  имя = \"круг\";\n}\n\
export function описать(ф: Фигура): string {\n  return ф.имя + ф.площадь();\n}\n\
export interface Одинокая { одна(): void }\n";
/// Never opened: its implementation is found, and its line read from the disk.
const SQUARE: &str = "src/квадрат.ts";
const SQUARE_TEXT: &str = "import { Фигура } from \"./фигуры\";\n\
export class Квадрат implements Фигура {\n  площадь() { return 4; }\n  имя = \"квадрат\";\n}\n";
const USES: &str = "src/main.ts";
const USES_TEXT: &str = "import { Фигура, Круг, Одинокая } from \"./фигуры\";\n\
const фигура: Фигура = new Круг();\nфигура.площадь();\n\
const слово = фигура.имя.toUpperCase();\nlet одинокая: Одинокая | undefined;\n";

fn details(running: &Running, path: &str) -> Vec<String> {
    let assist = running.assist(path);
    running.read(|cx| assist.read(cx).pick_details())
}

/// While Cmd is held the editor asks the server under the pointer; the click comes after the answer.
fn hover(running: &Running) {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
    while std::time::Instant::now() < until {
        running.settle();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// NAV-3 with the real server, the way the owner went: from a usage to the declaration of the interface,
/// from there to its usages and to its implementations, one in a file that is not open, the chosen one
/// opens, Back and Back again; by Cmd+click and Cmd+Alt+click with the pointer, Cyrillic names. Also: a
/// jump while the server starts, the implementations of a method call, a type the server does not know,
/// an interface without implementations, a jump out of `lib.es5.d.ts`.
#[cfg(unix)]
#[gpui_kit::test]
fn nav3_from_a_usage_to_the_interface_its_implementations_and_back_with_the_real_server(
    cx: &mut TestAppContext,
) {
    let files = [
        (SHAPES, SHAPES_TEXT),
        (SQUARE, SQUARE_TEXT),
        (USES, USES_TEXT),
    ];
    let Some(running) = started(&files, None, cx) else {
        return;
    };
    let cmd = running.read(gpui_kit::Modifiers::secondary_key);
    let cmd_alt = gpui_kit::Modifiers { alt: true, ..cmd };
    // The jump has come: the file of the interface is in front with the caret on its line. Not only the line:
    // the file is open after the first jump, and its caret stays there while another jump is on its way.
    let at_interface = |running: &Running| {
        running.active().as_deref() == Some(SHAPES)
            && line(running, SHAPES).is_some_and(|line| line == "export interface Фигура {")
    };

    // Right after the first file opens, while the server may still start: the jump waits for it. That it waits
    // for a server that has not answered yet is `navigation::nav3_a_jump_waits_for_a_server_that_starts_…`
    // with a server the test plays; the real one may be ready before the test looks.
    running.open_file(USES);
    running.caret_after(USES, "фигура: Фиг");
    press(&running, GO_TO_DECLARATION);
    running.wait_until("the declaration after the start", at_interface);
    assert_eq!(running.caret_line(SHAPES).1, 17);
    press(&running, BACK);
    assert_eq!(running.active().as_deref(), Some(USES));

    // Cmd+click on the usage: the declaration of the interface.
    let usage = running.point_after(USES, "фигура: Фиг");
    running.click_with(usage, cmd, hover);
    running.wait_until("the declaration", at_interface);

    // Cmd+click on the declaration: its usages, without it.
    let name = running.point_after(SHAPES, "interface Фиг");
    running.click_with(name, cmd, hover);
    running.wait_until("the usages", |running| !pick(running, SHAPES).is_empty());
    let usages = pick(&running, SHAPES);
    assert!(
        usages.contains(&"src/квадрат.ts:2".to_owned())
            && usages.contains(&"src/main.ts:2".to_owned()),
        "{usages:?}"
    );
    assert!(
        !usages.iter().any(|row| row.ends_with("src/фигуры.ts:1")),
        "{usages:?}"
    );
    running.press("escape");

    // Cmd+Alt+click on it: the implementations, the one in the file that is not open with its line.
    running.click_with(name, cmd_alt, |_| {});
    running.wait_until("the implementations", |running| {
        !pick(running, SHAPES).is_empty()
    });
    assert_eq!(running.carets(SHAPES), 1);
    assert_eq!(
        pick(&running, SHAPES),
        ["> src/фигуры.ts:5", "src/квадрат.ts:2"]
    );
    assert_eq!(
        details(&running, SHAPES),
        [
            "export class Круг implements Фигура {",
            "export class Квадрат implements Фигура {"
        ]
    );
    running.press("down");
    running.press("enter");
    running.wait_until("the chosen implementation", |running| {
        line(running, SQUARE).is_some_and(|line| line.starts_with("export class Квадрат"))
    });
    assert_eq!(running.caret_line(SQUARE).1, 13);

    // Back to the declaration, back to the usage.
    press(&running, BACK);
    assert_eq!(running.active().as_deref(), Some(SHAPES));
    assert_eq!(
        running.caret_line(SHAPES),
        ("export interface Фигура {".to_owned(), 20)
    );
    press(&running, BACK);
    assert_eq!(running.active().as_deref(), Some(USES));
    assert_eq!(
        running.caret_line(USES),
        ("const фигура: Фигура = new Круг();".to_owned(), 17)
    );

    // Cmd+Alt+B on a call of the method through the interface: both methods.
    running.caret_after(USES, "фигура.пло");
    press(&running, GO_TO_IMPLEMENTATION);
    running.wait_until("the methods", |running| !pick(running, USES).is_empty());
    assert_eq!(
        pick(&running, USES),
        ["> src/фигуры.ts:6", "src/квадрат.ts:3"]
    );
    running.press("enter");
    running.wait_until("the method of Круг", |running| {
        line(running, SHAPES).is_some_and(|line| line.trim() == "площадь() { return 3; }")
    });

    // What the server has nothing for is said.
    running.open_file(USES);
    running.caret_after(USES, "фигура: Фиг");
    press(&running, GO_TO_TYPE_DECLARATION);
    running.wait_until("the type", |running| note(running, USES).is_some());
    assert_eq!(
        note(&running, USES).as_deref(),
        Some("No type declaration of Фигура found")
    );
    running.press("escape");
    running.caret_after(USES, "одинокая: Один");
    press(&running, GO_TO_IMPLEMENTATION);
    running.wait_until("no implementations", |running| {
        note(running, USES).is_some()
    });
    assert_eq!(
        note(&running, USES).as_deref(),
        Some("No implementations of Одинокая found")
    );
    running.press("escape");

    // Out of the library of the server: its declaration lists its one usage, which opens.
    running.caret_after(USES, "toUpper");
    press(&running, GO_TO_DECLARATION);
    running.wait_until("lib.es5.d.ts", |running| {
        running
            .active()
            .is_some_and(|path| path.ends_with("lib.es5.d.ts"))
    });
    let library = running.active().unwrap();
    assert_eq!(
        running.caret_line(&library).0.trim(),
        "toUpperCase(): string;"
    );
    running.caret_after(&library, "toUpper");
    press(&running, GO_TO_DECLARATION);
    running.wait_until("the usage", |running| {
        running.active().as_deref() == Some(USES)
    });
    assert_eq!(
        running.caret_line(USES),
        ("const слово = фигура.имя.toUpperCase();".to_owned(), 25)
    );
    wait(running.app.processes.quit());
}

/// NAV-8 with the real server: interfaces with two implementations, one of them in a file that is never
/// opened; an abstract class; an interface that extends one; a class two levels down; Cyrillic names.
const MARKED: &str = "src/marked.ts";
const MARKED_TEXT: &str = "export interface Shape {
  area(): number;
  name: string;
}

export class Circle implements Shape {
  area(): number { return 3; }
  name = \"circle\";
}

export abstract class Base {
  abstract run(): void;
  stop(): void {}
}

export interface Фигура {
  площадь(): number;
}

export interface Именованная extends Фигура {
  имя(): string;
}

export class Animal {
  speak(): void {}
  move(): void {}
}

export class Dog extends Animal {
  speak(): void {}
}

export class Puppy extends Dog {
  speak(): void {}
  move(): void {}
}
";
/// Never opened until the end: its implementations are found on the disk.
const UNOPENED: &str = "src/unopened.ts";
const UNOPENED_TEXT: &str = "import { Shape, Base, Именованная } from \"./marked\";

export class Square implements Shape {
  area(): number { return 4; }
  name = \"square\";
}

export class Derived extends Base {
  run(): void {}
  stop(): void {}
}

export class Квадрат implements Именованная {
  площадь(): number { return 4; }
  имя(): string { return \"квадрат\"; }
}
";

fn marks_of(running: &Running, path: &str) -> Vec<(u32, String, String)> {
    let marks = running.line_marks(path);
    let shown = running.read(|cx| marks.read(cx).shown(cx)).into_iter();
    shown
        .map(|(line, kind, tooltip)| (line, format!("{kind:?}"), tooltip))
        .collect()
}

fn click_mark(running: &Running, path: &str, row: usize, kind: &str) {
    let marks = running.line_marks(path);
    let drawn = running.read(|cx| marks.read(cx).drawn()).into_iter();
    let mut drawn = drawn.filter(|drawn| drawn.row == row && format!("{:?}", drawn.kind) == kind);
    let mark = drawn
        .next()
        .unwrap_or_else(|| panic!("{kind} on line {row} of {path}"));
    running.click_with(mark.bounds.center(), gpui_kit::Modifiers::default(), |_| {});
}

/// NAV-8: which lines of the file get which marks from the real `tsc --lsp`; a click below lists the two
/// implementations, one of them in a file that is not open; a click above goes to the member of the
/// interface; Cyrillic names, two levels of classes and of interfaces.
#[cfg(unix)]
#[gpui_kit::test]
fn nav8_the_marks_of_the_real_server_and_their_clicks(cx: &mut TestAppContext) {
    let files = [(MARKED, MARKED_TEXT), (UNOPENED, UNOPENED_TEXT)];
    let Some(running) = project(&files, None, MARKED, cx) else {
        return;
    };
    running.wait_with_the_clock("the marks", |running| marks_of(running, MARKED).len() >= 20);
    let expected = [
        (0, "Implemented", "Is implemented by Circle, Square"),
        (1, "Implemented", "Is implemented in Circle, Square"),
        (2, "Implemented", "Is implemented in Circle, Square"),
        (6, "Implements", "Implements area in Shape"),
        (7, "Implements", "Implements name in Shape"),
        (10, "Implemented", "Is implemented by Derived"),
        (11, "Implemented", "Is implemented in Derived"),
        (12, "Overridden", "Is overridden in Derived"),
        (15, "Implemented", "Is implemented by Именованная, Квадрат"),
        (16, "Implemented", "Is implemented in Квадрат"),
        (19, "Implemented", "Is implemented by Квадрат"),
        (20, "Implemented", "Is implemented in Квадрат"),
        (23, "Overridden", "Is subclassed by Dog, Puppy"),
        (24, "Overridden", "Is overridden in Dog, Puppy"),
        (25, "Overridden", "Is overridden in Puppy"),
        (28, "Overridden", "Is subclassed by Puppy"),
        (29, "Overridden", "Is overridden in Puppy"),
        (29, "Overrides", "Overrides speak in Animal"),
        (33, "Overrides", "Overrides speak in Dog"),
        (34, "Overrides", "Overrides move in Animal"),
    ];
    let expected: Vec<(u32, String, String)> = expected
        .iter()
        .map(|(line, kind, text)| (*line, (*kind).to_owned(), (*text).to_owned()))
        .collect();
    assert_eq!(marks_of(&running, MARKED), expected);

    // Below, on the member of the interface: its two implementations, one in the file that is not open.
    click_mark(&running, MARKED, 1, "Implemented");
    running.wait_until("the implementations", |running| {
        !pick(running, MARKED).is_empty()
    });
    assert_eq!(
        pick(&running, MARKED),
        ["> src/marked.ts:7", "src/unopened.ts:4"]
    );
    let details = running.read(|cx| running.assist(MARKED).read(cx).pick_details());
    assert_eq!(
        details,
        [
            "area(): number { return 3; }",
            "area(): number { return 4; }"
        ],
        "the line of the file that is not open comes from the disk"
    );
    let is_open = running.read(|cx| running.app.tabs.read(cx).document(UNOPENED).is_some());
    assert!(!is_open, "{UNOPENED} is not opened");
    running.press("escape");

    // Above, on the member of the class: the member of the interface.
    click_mark(&running, MARKED, 6, "Implements");
    running.wait_until("the member of the interface", |running| {
        running.caret_line(MARKED) == ("  area(): number;".to_owned(), 2)
    });

    // Cyrillic and two levels of interfaces, in the other file once it is open.
    running.open_file(UNOPENED);
    running.wait_with_the_clock("the marks of the other file", |running| {
        marks_of(running, UNOPENED)
            .iter()
            .any(|(line, _, _)| *line == 13)
    });
    let other: Vec<(u32, String, String)> = marks_of(&running, UNOPENED);
    let other: Vec<(u32, String)> = other
        .into_iter()
        .map(|(line, _, text)| (line, text))
        .collect();
    assert_eq!(
        other,
        [
            (3, "Implements area in Shape".to_owned()),
            (4, "Implements name in Shape".to_owned()),
            (8, "Implements run in Base".to_owned()),
            (9, "Overrides stop in Base".to_owned()),
            (13, "Implements площадь in Фигура".to_owned()),
            (14, "Implements имя in Именованная".to_owned()),
        ]
    );
    click_mark(&running, UNOPENED, 13, "Implements");
    running.wait_until(
        "the member of the interface above the one above",
        |running| {
            line(running, MARKED).as_deref() == Some("  площадь(): number;")
                && running.active().as_deref() == Some(MARKED)
        },
    );
}

const USAGES: &str = "src/usages.ts";
const USAGES_TEXT: &str = "export interface Point { x: number; y: number; }
export function make(x: number, y: number): Point {
  return { x, y };
}
export function size({ x, y }: Point): number {
  return Math.hypot(x, y);
}
export function pick(value: string): string;
export function pick(value: number): number;
export function pick(value: string | number) { return value; }
pick(\"a\"); pick(1);
export default function main(): number { return size(make(1, 2)); }
";
const USING: &str = "src/using.ts";
const USING_TEXT: &str = "import main, { pick, type Point } from \"./usages\";
const p: Point = { x: 1, y: 2 };
console.log(p.x, main(), pick(2));
";

/// NAV-3 with the real server (docs/decisions/0037, 0044): Find Usages leaves out the declaration only, never
/// a usage that shares a place or a name with it: a shorthand property, a destructuring, overloads, a
/// default export, a usage where the search starts.
#[cfg(unix)]
#[gpui_kit::test]
fn nav3_find_usages_without_the_declaration_keeps_every_usage_with_the_real_server(
    cx: &mut TestAppContext,
) {
    let files = [(USAGES, USAGES_TEXT), (USING, USING_TEXT)];
    let Some(running) = project(&files, None, USAGES, cx) else {
        return;
    };
    running.open_file(USING);
    running.open_file(USAGES);
    // A search ends when its answer is shown: the window Find takes the focus from the editor then (NAV-3).
    // Until it does, the window shows the search before, which may have the same name; and an answer that
    // comes after the caret moved for the next search would take the key of that one.
    let focus = |running: &Running| running.update(|window, _| context_keys(window));
    let usages = |marker: &str, name: &str| -> Vec<String> {
        running.caret_after(USAGES, marker);
        let before = focus(&running);
        assert!(
            before.contains(key_contexts::EDITOR) && !before.has_value("tool-window", FIND_WINDOW),
            "the key of the search goes to the editor: {before:?}"
        );
        press(&running, FIND_USAGES);
        let title = format!(" of {name} in ");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let rows = loop {
            running.settle();
            let rows = running.rows(FIND_WINDOW).unwrap_or_default();
            let titled = rows.first().is_some_and(|row| row.contains(&title));
            let answered = focus(&running).has_value("tool-window", FIND_WINDOW);
            if answered && titled && running.selected_row(FIND_WINDOW).is_some() {
                break rows;
            }
            let (status, note) = (running.status(), note(&running, USAGES));
            assert!(
                std::time::Instant::now() < deadline,
                "the usages of {name} after {marker:?}: not in 30 s; the window Find has {rows:?}, the status \
                 bar {status:?}, the editor says {note:?}, the focus is in {:?}",
                focus(&running)
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        // Every usage in sight: the rows of the tool windows are as high as `look` says (UI-14), so the place at the
        // bottom, which has the focus now, is made taller by its keys.
        drop(rows);
        let stretch = running.shortcut(webcyclone_ui::STRETCH_TOOL_WINDOW);
        for _ in 0..6 {
            running.press(&stretch);
        }
        let rows = running.rows(FIND_WINDOW).unwrap_or_default();
        rows.into_iter()
            .map(|row| row.trim().to_owned())
            .filter(|row| !row.starts_with("src/"))
            .collect()
    };
    let has = |rows: &[String], line: &str, what: &str| {
        let found = rows.iter().filter(|row| row.contains(line)).count();
        assert!(found > 0, "{what}: {line:?} in {rows:?}");
    };
    let has_not = |rows: &[String], line: &str, what: &str| {
        assert!(
            !rows.iter().any(|row| row.contains(line)),
            "{what}: {line:?} in {rows:?}"
        );
    };

    // The property `x` of the interface: the shorthand, the destructuring, a use and a literal stay.
    let rows = usages("interface Point { ", "x");
    has(&rows, "return { x, y };", "a shorthand property");
    has(
        &rows,
        "export function size({ x, y }: Point)",
        "a destructuring",
    );
    has(&rows, "console.log(p.x", "a use in another file");
    has(&rows, "const p: Point = { x: 1", "a literal");
    has_not(&rows, "export interface Point", "the declaration");

    // The parameter `x`: the shorthand that is its usage stays.
    let rows = usages("make(", "x");
    has(
        &rows,
        "return { x, y };",
        "the shorthand is a usage of the parameter",
    );

    // The shorthand itself, where the search starts: what it uses, and it stays a usage.
    let rows = usages("return { ", "x");
    has(
        &rows,
        "return { x, y };",
        "the usage where the search starts",
    );

    // Overloads: every call and the import stay, the signatures go.
    let rows = usages("export function pi", "pick");
    has(&rows, "pick(\"a\"); pick(1);", "the calls");
    has(&rows, "import main, { pick", "the import");
    has(
        &rows,
        "console.log(p.x, main(), pick(2));",
        "a call in another file",
    );
    has_not(&rows, "export function pick", "the signatures");

    // The default export: the import line and the call stay.
    let rows = usages("export default function ", "main");
    has(&rows, "import main", "the default import");
    has(&rows, "console.log(p.x, main()", "the call");
    has_not(&rows, "export default function main", "the declaration");
}

const HARD: &str = "src/hard.ts";
/// The declarations of the independent review of stage 2a (findings 7, 8, 11), then class expressions with
/// a name, in a function, and an object that implements an interface by its type.
const HARD_TEXT: &str = "import { Declared } from \"./decl\";
export class Base {
  static create(): Base { return new Base(); }
  #secret = 1;
  run(): void {}
  go(x: string): void;
  go(x: number): void;
  go(x: string | number): void {}
}
export class Child extends Base {
  create(): void {}
  #secret = 2;
  run(): void {}
  go(x: string | number): void {}
}
export class Other {
  run(): void {}
}
export const Mixed = class extends Base {
  run(): void {}
};
export class Handler<T extends (e: string) => void> extends Base {
  run(): void {}
}
export class MyError extends Error {
  message = \"x\";
}
export class One extends Base { run(): void {} go(x: string | number): void {} }
export class FromDecl extends Declared {
  run(): void {}
}
export interface Left { size(): number; }
export interface Right { size(): number; }
export class Both implements Left, Right {
  size(): number { return 1; }
}
export interface Merged { first(): void; }
export interface Merged { second(): void; }
export class ImplMerged implements Merged {
  first(): void {}
  second(): void {}
}
export const Named = class Inside extends Base {
  run(): void {}
};
export function factory() {
  class Inner extends Base {
    run(): void {}
  }
  return Inner;
}
export const literal: Left = {
  size() { return 1; },
};
export class Statics {
  static make(): void {}
  private hidden(): void {}
  protected kept(): void {}
}
export class MoreStatics extends Statics {
  static make(): void {}
  kept(): void {}
}
";
const DECL: &str = "src/decl.d.ts";
const DECL_TEXT: &str = "export declare class Declared {\n  run(): void;\n}\n";
const DEFAULT: &str = "src/default.ts";
const DEFAULT_TEXT: &str =
    "import { Base } from \"./hard\";\nexport default class extends Base {\n  run(): void {}\n}\n";

/// NAV-8, NAV-3 on declarations that are easy to get wrong, with the real `tsc --lsp`: a static member
/// and one of an instance are not one member; `#names` and `private` members are not overridden; one mark
/// for the overloads of a member, on the signature with the body; class expressions are types, an object
/// is not.
#[cfg(unix)]
#[gpui_kit::test]
fn nav8_the_marks_of_the_real_server_on_hard_declarations(cx: &mut TestAppContext) {
    let files = [
        (HARD, HARD_TEXT),
        (DECL, DECL_TEXT),
        (DEFAULT, DEFAULT_TEXT),
    ];
    let Some(running) = project(&files, None, HARD, cx) else {
        return;
    };
    running.wait_with_the_clock("the marks", |running| !marks_of(running, HARD).is_empty());
    let expected = [
        (
            1,
            "Overridden",
            "Is subclassed by Child, Mixed, Handler, One, Named, Inner, default",
        ),
        // `run` of every class under Base, the class expressions and the default class too.
        (
            4,
            "Overridden",
            "Is overridden in Child, Mixed, Handler, One, Named, Inner, default",
        ),
        // The overloads of `go`: one mark, on the signature with the body. The static `create` and the one
        // of the instance in Child, `#secret` of both: none.
        (7, "Overridden", "Is overridden in Child, One"),
        (12, "Overrides", "Overrides run in Base"),
        (13, "Overrides", "Overrides go in Base"),
        (19, "Overrides", "Overrides run in Base"),
        (22, "Overrides", "Overrides run in Base"),
        // `Error` of the library is an interface: as the server says (docs/decisions/0039).
        (25, "Implements", "Implements message in Error"),
        // Two members on one line: both marks, the first one is drawn (docs/decisions/0039).
        (27, "Overrides", "Overrides run in Base"),
        (27, "Overrides", "Overrides go in Base"),
        (29, "Overrides", "Overrides run in Declared"),
        // The object of the type Left is no type: not among the ones that implement it.
        (31, "Implemented", "Is implemented by Both"),
        (31, "Implemented", "Is implemented in Both"),
        (32, "Implemented", "Is implemented by Both"),
        (32, "Implemented", "Is implemented in Both"),
        (34, "Implements", "Implements size in Left, Right"),
        (36, "Implemented", "Is implemented by ImplMerged"),
        (36, "Implemented", "Is implemented in ImplMerged"),
        (37, "Implemented", "Is implemented by ImplMerged"),
        (37, "Implemented", "Is implemented in ImplMerged"),
        (39, "Implements", "Implements first in Merged"),
        (40, "Implements", "Implements second in Merged"),
        (43, "Overrides", "Overrides run in Base"),
        (47, "Overrides", "Overrides run in Base"),
        // The static `make` is overridden by a static one, but the server does not name it as an
        // implementation: no mark below; above, there is. A `private` member: none.
        (54, "Overridden", "Is subclassed by MoreStatics"),
        (57, "Overridden", "Is overridden in MoreStatics"),
        (60, "Overrides", "Overrides make in Statics"),
        (61, "Overrides", "Overrides kept in Statics"),
    ];
    let expected: Vec<(u32, String, String)> = expected
        .iter()
        .map(|(line, kind, text)| (*line, (*kind).to_owned(), (*text).to_owned()))
        .collect();
    assert_eq!(marks_of(&running, HARD), expected);

    // Below, on the body of the overloads: the two overrides, not the body itself.
    click_mark(&running, HARD, 7, "Overridden");
    running.wait_until("the overrides", |running| !pick(running, HARD).is_empty());
    assert_eq!(pick(&running, HARD), ["> src/hard.ts:14", "src/hard.ts:28"]);
    running.press("escape");

    // Above, from the static member: the static member of the base.
    running.caret_after(HARD, "MoreStatics extends Statics {\n");
    running.wait_with_the_clock("the line on the screen", |running| {
        let marks = running.line_marks(HARD);
        let drawn = running.read(|cx| marks.read(cx).drawn());
        drawn.iter().any(|drawn| drawn.row == 60)
    });
    click_mark(&running, HARD, 60, "Overrides");
    running.wait_until("the static member of the base", |running| {
        running.caret_line(HARD) == ("  static make(): void {}".to_owned(), 9)
    });

    // The class without a name, and the class of a declaration file with its subclass.
    running.open_file(DEFAULT);
    running.wait_with_the_clock("the marks of the default class", |running| {
        !marks_of(running, DEFAULT).is_empty()
    });
    let overrides = (
        2,
        "Overrides".to_owned(),
        "Overrides run in Base".to_owned(),
    );
    assert_eq!(marks_of(&running, DEFAULT), [overrides]);
    running.open_file(DECL);
    running.wait_with_the_clock("the marks of the declaration file", |running| {
        !marks_of(running, DECL).is_empty()
    });
    let below = [
        (
            0,
            "Overridden".to_owned(),
            "Is subclassed by FromDecl".to_owned(),
        ),
        (
            1,
            "Overridden".to_owned(),
            "Is overridden in FromDecl".to_owned(),
        ),
    ];
    assert_eq!(marks_of(&running, DECL), below);
}
