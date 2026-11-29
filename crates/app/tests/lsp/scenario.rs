//! The acceptance of NAV-1 and NAV-2 in the application: `webcyclone <directory>` with the real services
//! and the real `tsc --lsp` of TypeScript 7 of a trusted project, the keys of the user in the editor.
//!
//! The package is downloaded by the service `downloads`, with its checksum, into the temporary directory of
//! the target, the same one as `real.rs` uses, and linked into `node_modules` of the project. Without the
//! network the test is skipped and says so.

use std::{path::Path, sync::Arc};

use gpui_kit::TestAppContext;
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Curl, NetworkDownloads, Registry, TrustLevel,
    api::downloads::Downloads as _,
    testing::{plugin, wait},
};
use webcyclone_editor::{PARAMETER_INFO, QUICK_DOCUMENTATION};

use crate::window::Running;

const A: &str = "src/a.ts";
const B: &str = "src/b.ts";
const A_TEXT: &str = "// Модуль с кириллицей и эмодзи 😀\n\
export function приветствовать(имя: string, раз: number): string {\n\
\u{20}\u{20}return `😀 привет, ${имя}!`.repeat(раз);\n\
}\n";
const B_TEXT: &str = "const s = \"👩‍👩‍👧 семья\"; const длина = s.length;\n";

/// The package of the pinned version in the cache of the tests; `None` without the network, if that is said
/// (`support::OFFLINE`).
fn package() -> Option<std::path::PathBuf> {
    let registry = Registry::new();
    let host_less = lsp::package_url().zip(lsp::package_sha512())?;
    let download = webcyclone_core::api::downloads::Download {
        id: "cache.package".into(),
        url: host_less.0,
        sha512: host_less.1.into(),
        content: webcyclone_core::api::downloads::DownloadContent::TarGz,
    };
    registry
        .register(plugin("cache", vec![download.into()]), TrustLevel::BuiltIn)
        .unwrap();
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lsp-downloads");
    let downloads = NetworkDownloads::new(registry, Some(cache), Arc::new(Curl::new(None)));
    match wait(downloads.fetch("cache.package".into())) {
        Ok(directory) => Some(Path::new(&directory).join("package")),
        Err(error) if error.code == "downloads.failed" => {
            let what = format!("TypeScript {}", lsp::PINNED);
            crate::support::cannot_download(&what, &error);
            None
        }
        Err(error) => panic!("{error}"),
    }
}

#[cfg(unix)]
#[gpui_kit::test]
fn nav2_a_trusted_project_completes_imports_signs_hovers_and_saves_with_the_real_server(
    cx: &mut TestAppContext,
) {
    let Some(package) = package() else {
        return;
    };
    let version = format!(
        "{{\"name\": \"typescript\", \"version\": \"{}\"}}",
        lsp::PINNED
    );
    let files = [
        (
            "tsconfig.json",
            r#"{"compilerOptions": {"strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler"}, "include": ["src"]}"#,
        ),
        (A, A_TEXT),
        (B, B_TEXT),
        ("node_modules/typescript/package.json", version.as_str()),
    ];
    let before = |root: &Path, config: &Path| {
        let native = root.join(format!(
            "node_modules/@typescript/typescript-{}",
            lsp::platform().unwrap()
        ));
        std::fs::create_dir_all(native.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&package, native).unwrap();
        // The user trusted the project before: the mark is outside of it, by its real path.
        let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
        std::fs::write(config.join("trusted-projects.toml"), text).unwrap();
    };
    let running = Running::start(&files, before, webcyclone_app::register_builtin_plugins, cx);
    running.cx.borrow().executor().allow_parking();
    running.wait_until("the trust is read", |running| {
        running.app.trust.is_trusted()
    });

    running.open_file(B);
    let ready = format!("TypeScript {}", lsp::PINNED);
    running.wait_until("the server says hello", |running| {
        running.status().contains(&ready)
    });

    // The caret at the end, a name of the other module typed key by key.
    running.caret_after(B, "s.length;\n");
    for letter in ["п", "р", "и", "в", "е"] {
        running.type_text(letter);
    }
    let assist = running.assist(B);
    running.wait_until("the list has the name of the other module", |running| {
        let labels = running.read(|cx| assist.read(cx).completion_labels());
        labels.iter().any(|label| label == "приветствовать")
    });
    // Down to it, if it is not the first one, and its details with the import.
    while running.read(|cx| assist.read(cx).chosen_label()).as_deref() != Some("приветствовать")
    {
        running.press("down");
    }
    // The details about the text as it is: those of a letter before are shown too until the answer comes,
    // with the same words, but Enter puts in the import only with these.
    running.wait_until("the details of the item", |running| {
        running.read(|cx| {
            let assist = assist.read(cx);
            let detail = assist.chosen_detail();
            detail.as_deref() == Some("Add import from \"./a\"")
                && assist.chosen_details_are_current(cx)
        })
    });
    running.press("enter");
    let text = running.text(B);
    assert!(
        text.starts_with("import { приветствовать } from \"./a\";\n"),
        "{text}"
    );
    assert!(text.ends_with("s.length;\nприветствовать"), "{text}");

    // The signature, typed and asked for.
    running.type_text("(");
    running.wait_until("the signature", |running| {
        running.read(|cx| assist.read(cx).signature()).is_some()
    });
    let (label, active) = running.read(|cx| assist.read(cx).signature()).unwrap();
    assert_eq!(label, "приветствовать(имя: string, раз: number): string");
    assert_eq!(&label[active.unwrap()], "имя: string");
    running.type_text("\"мир 😀\", 2");
    running.press(&running.shortcut(PARAMETER_INFO));
    running.wait_until("the second parameter", |running| {
        let signature = running.read(|cx| assist.read(cx).signature());
        signature.is_some_and(|(label, active)| {
            active.is_some_and(|active| &label[active] == "раз: number")
        })
    });
    running.press("escape");

    // What the server says about the name, from the keyboard.
    running.caret_after(B, "\nприв");
    running.press(&running.shortcut(QUICK_DOCUMENTATION));
    let editor = running.editor(B);
    running.wait_until("the hover", |running| {
        running.read(|cx| editor.read(cx).hover_popover().is_some())
    });
    let hover = running
        .read(|cx| editor.read(cx).hover_popover().cloned())
        .unwrap();
    assert!(
        format!("{:?}", hover.hover).contains("function приветствовать"),
        "{:?}",
        hover.hover
    );

    // Saved: the text on the disk is the one of the editor, and the server heard of it.
    running.execute("editor.save", Vec::new());
    let on_disk = running.file(B);
    assert_eq!(on_disk, running.text(B));
    assert!(
        on_disk.contains("приветствовать(\"мир 😀\", 2)"),
        "{on_disk}"
    );
    assert!(
        on_disk.starts_with("import { приветствовать } from \"./a\";"),
        "{on_disk}"
    );
    wait(running.app.processes.quit());
}
