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

use gpui_kit::{TestAppContext, component::input::Undo, test::TestQueryExt as _};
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
    FIND_USAGES, FIND_WINDOW, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION, OPTIMIZE_IMPORTS, REFORMAT,
    RENAME, SHOW_INTENTIONS,
};

use crate::window::Running;

/// Prettier of the projects of the tests: the latest version of npm on 2026-11-26.
const PRETTIER: &str = "3.10.1";
const PRETTIER_URL: &str = "https://registry.npmjs.org/prettier/-/prettier-3.10.1.tgz";
/// `dist.integrity` of the version in the registry.
const PRETTIER_SHA512: &str =
    "70vp3ZUYoPlFbF9uiTdXHUUCGEIp7d4+6p+8DYbkm2jP7x/3i/paXVF6dopSI3zd/CEitrZN1rc4i85xWmmXlg==";

const CONFIG: &str = r#"{"compilerOptions": {"strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler", "noEmit": true}, "include": ["src"]}"#;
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

/// A package of npm in the cache of the tests; `None` without the network.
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
    let downloads = NetworkDownloads::new(registry, Some(cache), Arc::new(Curl));
    match wait(downloads.fetch(id.into())) {
        Ok(directory) => Some(Path::new(&directory).join("package")),
        Err(error) if error.code == "downloads.failed" => {
            eprintln!("SKIPPED: {id} cannot be downloaded: {error}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

fn typescript() -> Option<PathBuf> {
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
    let version = format!(
        "{{\"name\": \"typescript\", \"version\": \"{}\"}}",
        lsp::PINNED
    );
    let mut all = vec![
        ("tsconfig.json", CONFIG),
        ("node_modules/typescript/package.json", version.as_str()),
    ];
    all.extend_from_slice(files);
    let prettier = prettier.map(Path::to_owned);
    let before = move |root: &Path, config: &Path| {
        let native = root.join(format!(
            "node_modules/@typescript/typescript-{}",
            lsp::platform().unwrap()
        ));
        std::fs::create_dir_all(native.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&package, native).unwrap();
        if let Some(prettier) = &prettier {
            std::os::unix::fs::symlink(prettier, root.join("node_modules/prettier")).unwrap();
        }
        let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
        std::fs::write(config.join("trusted-projects.toml"), text).unwrap();
    };
    let running = Running::start(&all, before, webcyclone_app::register_builtin_plugins, cx);
    running.cx.borrow().executor().allow_parking();
    running.wait_until("the trust is read", |running| {
        running.app.trust.is_trusted()
    });
    Some(running)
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
    assert_eq!(running.caret_line(A).1, 30, "the end of the name");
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
    assert_eq!(rows[0], "5 usages of приветствовать in 3 files", "{rows:?}");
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

/// The acceptance scenario of the stage, by the keys of the default keymap only: `webcyclone <directory>`
/// → double Shift → the name of a symbol → Enter → Find Usages → a usage → Rename → the new name → Save
/// All. The files on the disk are checked and `tsc` builds the project.
#[cfg(unix)]
#[gpui_kit::test]
fn nav6_nav3_nav4_the_acceptance_scenario_of_the_stage(cx: &mut TestAppContext) {
    let fixed_b = B_TEXT.replace(
        "import { приветствовать, Круг }",
        "import { приветствовать, приветствие, Круг }",
    );
    let Some(running) = project(
        &[(A, A_TEXT), (B, fixed_b.as_str()), (C, C_TEXT)],
        None,
        B,
        cx,
    ) else {
        return;
    };
    // Double Shift: Search Everywhere; the name of a symbol; Enter opens its place.
    running.tap_twice("shift");
    running.type_text("приветствовать");
    running.wait_until("the symbol", |running| {
        let found = running.update(|window, _| {
            let rows = window.find_all_by_role(gpui_kit::Role::ListBoxOption);
            rows.iter()
                .filter_map(|row| row.label().map(str::to_owned))
                .collect::<Vec<_>>()
        });
        found.iter().any(|row| row.starts_with("приветствовать"))
    });
    running.press("enter");
    running.wait_until("the place of the symbol", |running| {
        line(running, A).is_some_and(|line| line.starts_with("export function приветствовать"))
    });

    // Find Usages; a usage in another file; there, Rename. The file `c.ts` stays closed.
    running.press(&running.shortcut(FIND_USAGES));
    running.wait_until("the usages", |running| {
        running
            .rows(FIND_WINDOW)
            .is_some_and(|rows| !rows.is_empty())
    });
    running.expand_all(FIND_WINDOW);
    let rows = running.rows(FIND_WINDOW).unwrap();
    let usage = rows
        .iter()
        .find(|row| row.starts_with("console.log("))
        .cloned();
    running.click_row(FIND_WINDOW, &usage.unwrap_or_else(|| panic!("{rows:?}")), 2);
    running.wait_until("the usage", |running| {
        line(running, B).is_some_and(|line| line.starts_with("console.log("))
    });
    press(&running, RENAME);
    let assist = running.assist(B);
    let value = || running.read(|cx| assist.read(cx).rename_value(cx));
    running.wait_until("the field", |_| value().is_some());
    running.type_text("здороваться");
    running.press("enter");
    running.wait_until("the new name", |running| {
        running.file(C).contains("здороваться")
    });

    // Save All; the disk; the build.
    running.press(&running.shortcut("editor.save-all"));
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
    wait(running.app.processes.quit());
}

/// The symbols and the usages before a file is open, in a monorepo of ten packages: the plugin starts the
/// server and gives it a file of every `tsconfig.json` (docs/plans/stage-2/api-guide.md). The time it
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
