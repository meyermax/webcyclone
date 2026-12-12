//! The plugin against the real `tsc --lsp` of TypeScript 7 (NAV-1, NAV-2): the real services of processes
//! and downloads, a project on the disk with Cyrillic and emoji in its code, the documents in memory.
//!
//! The package of the pinned version is downloaded from registry.npmjs.org by the service `downloads`, with
//! its checksum, into the temporary directory of the target, and used again in the next runs. Without the
//! network the tests are skipped and say so.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Curl, LocalProject, NetworkDownloads, Runtime, SystemProcesses, TrustLevel,
    api::{
        Host,
        documents::{Document, DocumentEdits, Documents as _},
        downloads::Downloads as _,
        languages::{CompletionItem, SignatureReason},
        status_bar::StatusLevel,
        text::TextEdit,
    },
    testing::{MemoryDocuments, Pool, TestHost, eventually, wait},
};

const A: &str = "src/a.ts";
const B: &str = "src/b.ts";

const A_TEXT: &str = "// Модуль с кириллицей и эмодзи 😀\n\
export function приветствовать(имя: string, раз: number): string {\n\
\u{20}\u{20}return `😀 привет, ${имя}!`.repeat(раз);\n\
}\n";
const B_TEXT: &str = "const s = \"👩‍👩‍👧 семья\"; const длина = s.length;\n";

struct Real {
    test: TestHost,
    documents: MemoryDocuments,
    processes: SystemProcesses,
    downloads: NetworkDownloads,
    _dir: tempfile::TempDir,
    root: PathBuf,
}

/// TypeScript 7 in the project, and whether the project is trusted.
#[derive(Clone, Copy, PartialEq)]
enum Project {
    WithTypescript { trusted: bool },
    WithoutTypescript,
}

impl Real {
    /// `None` without the network, if that is said: the reason is printed.
    fn new(project: Project) -> Option<Self> {
        let (real, package) = Self::bare()?;
        real.write("tsconfig.json", r#"{"compilerOptions": {"strict": true, "target": "es2022", "module": "esnext", "moduleResolution": "bundler"}, "include": ["src"]}"#);
        real.write(A, A_TEXT);
        real.write(B, B_TEXT);
        if let Project::WithTypescript { trusted } = project {
            real.install_typescript(&package);
            real.test.trust.set(trusted);
        }
        Some(real)
    }

    /// The project without files, and the downloaded package; `None` without the network.
    fn bare() -> Option<(Self, PathBuf)> {
        let runtime: Arc<dyn Runtime> = Pool::new(4);
        let test = TestHost::new(runtime.clone());
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("проект 😀").canonicalize_or_create();
        let project_service = LocalProject::new(&root, runtime.clone())
            .unwrap()
            .with_trust(test.trust.clone());
        let paths = project_service.paths().clone();
        paths.find_real_root();
        let documents = MemoryDocuments::new(test.calls.clone(), paths.clone(), runtime.clone());
        let processes =
            SystemProcesses::new(test.registry.clone(), paths, test.trust.clone(), &*runtime);
        let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lsp-downloads");
        let downloads = NetworkDownloads::new(
            test.registry.clone(),
            Some(cache),
            Arc::new(Curl::new(Some(root.clone()))),
        );
        let host = Host {
            documents: Arc::new(documents.clone()),
            project: Arc::new(project_service),
            processes: Arc::new(processes.clone()),
            downloads: Arc::new(downloads.clone()),
            ..test.host()
        };
        test.registry
            .register(lsp::plugin(host), TrustLevel::BuiltIn)
            .unwrap();
        let real = Self {
            test,
            documents,
            processes,
            downloads,
            _dir: dir,
            root,
        };
        let package = real.package()?;
        Some((real, package))
    }

    /// The package of the pinned version, downloaded with its checksum; `None` without the network, if
    /// that is said (`support::OFFLINE`).
    fn package(&self) -> Option<PathBuf> {
        match wait(self.downloads.fetch("lsp.package".into())) {
            Ok(directory) => Some(PathBuf::from(directory).join("package")),
            Err(error) if error.code == "downloads.failed" => {
                let what = format!("TypeScript {}", lsp::PINNED);
                crate::support::cannot_download(&what, &error);
                None
            }
            Err(error) => panic!("{error}"),
        }
    }

    /// The way npm installs it: the package of the platform next to `typescript`. A link to the downloaded
    /// one, so that the test does not copy 27 MB.
    fn install_typescript(&self, package: &Path) {
        let version = format!(
            "{{\"name\": \"typescript\", \"version\": \"{}\"}}",
            lsp::PINNED
        );
        self.write("node_modules/typescript/package.json", &version);
        let native = format!(
            "node_modules/@typescript/typescript-{}",
            lsp::platform().unwrap()
        );
        fs::create_dir_all(self.root.join("node_modules/@typescript")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(package, self.root.join(&native)).unwrap();
        let of_package = fs::read_to_string(package.join("package.json")).unwrap();
        self.documents
            .add_file(&format!("{native}/package.json"), &of_package);
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        self.documents.add_file(path, text);
    }

    fn status(&self) -> Option<(String, StatusLevel)> {
        let items = self.test.services.status_items.items("en").into_iter();
        let mut items = items.filter(|item| item.id == "lsp.status");
        items.next().map(|item| (item.text, item.level))
    }

    fn tooltip(&self) -> String {
        let items = self.test.services.status_items.items("en").into_iter();
        let mut items = items.filter(|item| item.id == "lsp.status");
        items
            .next()
            .and_then(|item| item.tooltip)
            .unwrap_or_default()
    }

    fn notifications(&self) -> Vec<String> {
        let shown = self.test.services.notifications.shown("en").into_iter();
        shown.map(|shown| shown.id).collect()
    }

    fn is_ready(&self) -> bool {
        self.status() == Some((format!("TypeScript {}", lsp::PINNED), StatusLevel::Normal))
    }

    fn run(&self, command: &str) {
        wait(self.test.calls.run_command(command, Vec::new()).unwrap()).unwrap();
    }

    fn document(&self, path: &str) -> Document {
        let open = self.documents.open_documents().into_iter();
        let document = open.into_iter().find(|document| document.path == path);
        document.expect("open")
    }

    fn text(&self, path: &str) -> String {
        self.documents.text(path.into()).unwrap().text
    }

    fn text_of_file(&self, path: &str) -> String {
        self.documents.file(path).expect("written")
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        wait(self.processes.quit());
    }
}

trait CreateDirectory {
    fn canonicalize_or_create(self) -> PathBuf;
}

impl CreateDirectory for PathBuf {
    fn canonicalize_or_create(self) -> PathBuf {
        fs::create_dir_all(&self).unwrap();
        self.canonicalize().unwrap()
    }
}

/// Open a file, type, complete with an import, hover, signature: what NAV-2 asks for.
fn scenario(real: &Real) {
    real.documents.open(B);
    eventually(|| real.is_ready());

    // After the family emoji (8 units of UTF-16, 25 bytes): the server has the same text.
    let at = real.documents.after(B, "const дл");
    let hover = wait(real.test.calls.hover(&real.document(B), at).unwrap())
        .unwrap()
        .unwrap();
    assert!(
        hover.value.contents.contains("const длина: number"),
        "{:?}",
        hover.value
    );

    // A name of another module: the item imports it.
    let document = real.documents.type_after(B, "s.length;\n", "приве");
    let caret = real.documents.after(B, "s.length;\nприве");
    let list = wait(real.test.calls.complete(&document, caret, None).unwrap())
        .unwrap()
        .unwrap();
    let items = &list.value.items;
    let item: &CompletionItem = items
        .iter()
        .find(|item| item.label == "приветствовать")
        .unwrap_or_else(|| {
            panic!(
                "{:?}",
                items
                    .iter()
                    .map(|item| &item.label)
                    .take(20)
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(item.origin.as_deref(), Some("./a"));
    let edit = item.edit.clone().unwrap();
    assert_eq!(edit.insert.start, caret.with_character(0));
    assert_eq!(edit.insert.end, caret);
    let details = real
        .test
        .calls
        .resolve_completion(&list.provider, &document, &item.data);
    let details = wait(details.unwrap()).unwrap();
    assert_eq!(details.detail.as_deref(), Some("Add import from \"./a\""));
    let mut edits = details.additional_edits;
    assert!(
        edits[0]
            .new_text
            .contains("import { приветствовать } from \"./a\""),
        "{edits:?}"
    );
    edits.push(TextEdit::new(edit.insert, edit.new_text));
    let edits = DocumentEdits {
        path: B.into(),
        version: Some(document.version),
        edits,
    };
    wait(real.documents.apply(vec![edits])).unwrap();
    let text = real.text(B);
    assert!(
        text.starts_with("import { приветствовать } from \"./a\";\n"),
        "{text}"
    );
    assert!(text.ends_with("s.length;\nприветствовать"), "{text}");

    // The signature, first parameter, then the second.
    let document = real.documents.type_after(B, "\nприветствовать", "(");
    let caret = real.documents.after(B, "\nприветствовать(");
    let reason = SignatureReason::Typed("(".into());
    let help = wait(
        real.test
            .calls
            .signatures(&document, caret, reason)
            .unwrap(),
    )
    .unwrap()
    .unwrap();
    let signature = &help.value.signatures[help.value.active_signature as usize];
    assert_eq!(
        signature.label,
        "приветствовать(имя: string, раз: number): string"
    );
    assert_eq!(help.value.active_parameter, Some(0));
    let first = &signature.parameters[0].label;
    assert_eq!((first.start, first.end), (15, 26), "UTF-16 in the label");
    let document = real
        .documents
        .type_after(B, "\nприветствовать(", "\"мир 😀\", ");
    let caret = real.documents.after(B, "\"мир 😀\", ");
    let help = wait(
        real.test
            .calls
            .signatures(&document, caret, SignatureReason::Moved)
            .unwrap(),
    );
    let help = help.unwrap().unwrap();
    assert_eq!(help.value.active_parameter, Some(1));

    // The hover of what was imported.
    let at = real.documents.after(B, "\nприв");
    let hover = wait(real.test.calls.hover(&real.document(B), at).unwrap())
        .unwrap()
        .unwrap();
    assert!(
        hover
            .value
            .contents
            .contains("function приветствовать(имя: string, раз: number): string"),
        "{:?}",
        hover.value
    );
}

trait WithCharacter {
    fn with_character(self, character: u32) -> Self;
}

impl WithCharacter for webcyclone_core::api::text::Position {
    fn with_character(self, character: u32) -> Self {
        Self { character, ..self }
    }
}

#[test]
fn nav2_the_real_server_of_a_trusted_project_completes_imports_hovers_and_signs() {
    let Some(real) = Real::new(Project::WithTypescript { trusted: true }) else {
        return;
    };
    scenario(&real);
    assert_eq!(real.notifications(), Vec::<String>::new());
    assert_eq!(real.processes.running_count(), 1);
    let tooltip = real.tooltip();
    assert!(
        tooltip.contains("The language server of the project: node_modules/"),
        "{tooltip}"
    );
}

/// NAV-1: the item of the language says how long the steps of the start of its server took, so that a person who
/// waits for the server sees which of them it was: the process, the answer of the server, its first diagnostics.
#[test]
fn nav1_the_item_says_how_long_the_steps_of_the_start_of_the_real_server_took() {
    let Some(real) = Real::new(Project::WithTypescript { trusted: true }) else {
        return;
    };
    scenario(&real);
    eventually(|| real.tooltip().contains(", first diagnostics "));
    let tooltip = real.tooltip();
    // The times come first: a tooltip is one line, and a long path of the server must not push them off the screen.
    let steps = tooltip
        .strip_prefix("Start: process ")
        .and_then(|steps| steps.split_once(" s. The language server of the project: "))
        .map(|(steps, _)| steps)
        .unwrap_or_else(|| panic!("the steps of the start, then the server: {tooltip}"));
    let seconds: Vec<f64> = steps
        .split(" s")
        .filter_map(|part| part.rsplit(' ').next()?.parse().ok())
        .collect();
    assert_eq!(
        seconds.len(),
        3,
        "the process, the answer, the first diagnostics: {tooltip}"
    );
    assert!(
        seconds[0] <= seconds[1] && seconds[1] <= seconds[2],
        "each step is counted from the same start: {tooltip}"
    );
}

/// The processes of the machine: the number, the number of the parent, the command line.
fn processes_of_the_machine() -> Vec<(u32, u32, String)> {
    let output = std::process::Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,command="])
        .output()
        .unwrap();
    let lines = String::from_utf8_lossy(&output.stdout).into_owned();
    let process = |line: &str| {
        let mut parts = line.split_whitespace();
        let (pid, parent) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        Some((pid, parent, parts.collect::<Vec<_>>().join(" ")))
    };
    lines.lines().filter_map(process).collect()
}

/// NAV-1, REL-1 (docs/decisions/0122): with the setting `lsp.typescript-server-python` the real server is the
/// child of the real python, does the same work through the pipes of the application, and both end with it.
#[cfg(target_os = "macos")]
#[test]
fn nav1_rel1_the_real_server_works_as_the_child_of_the_python_the_person_names() {
    let Some(real) = Real::new(Project::WithTypescript { trusted: true }) else {
        return;
    };
    real.test.settings.set(lsp::PYTHON, "/usr/bin/python3");
    scenario(&real);
    assert_eq!(real.processes.running_count(), 1);

    let processes = processes_of_the_machine();
    let me = std::process::id();
    let python = processes
        .iter()
        .find(|(_, parent, command)| *parent == me && command.contains(lsp::UNDER_PYTHON))
        .unwrap_or_else(|| panic!("the python is the child of the application: {processes:?}"));
    let server = processes
        .iter()
        .find(|(_, parent, command)| *parent == python.0 && command.ends_with("--lsp --stdio"))
        .unwrap_or_else(|| panic!("the server is the child of the python: {processes:?}"));
    let (python, server) = (python.0, server.0);

    drop(real);
    eventually(|| {
        let processes = processes_of_the_machine();
        !processes
            .iter()
            .any(|(pid, ..)| *pid == python || *pid == server)
    });
}

#[test]
fn nav1_in_a_project_that_is_not_trusted_the_downloaded_server_runs() {
    let Some(real) = Real::new(Project::WithTypescript { trusted: false }) else {
        return;
    };
    // The downloaded one is there already: it runs without asking, the project's own does not.
    scenario(&real);
    assert_eq!(real.processes.running_count(), 1);
    let tooltip = real.tooltip();
    assert!(
        tooltip.contains("The downloaded language server: /"),
        "{tooltip}"
    );
}

#[test]
fn nav1_a_project_without_typescript_gets_the_downloaded_server() {
    let Some(real) = Real::new(Project::WithoutTypescript) else {
        return;
    };
    scenario(&real);
    let tooltip = real.tooltip();
    assert!(
        tooltip.contains("The downloaded language server: /"),
        "{tooltip}"
    );
    // And the user may ask for it again: it is there, nothing is downloaded twice.
    real.run("lsp.download");
    eventually(|| real.is_ready());
}

/// PL-1, QA-2: an example of the SDK opened as a project, without `npm install` (`plugins/examples/acme.todo`): the
/// real language server takes the types of the API from `webcyclone.d.ts` and the options from `tsconfig.json` of the
/// folder. A typo in a service of the API in a module of the example is an error that names the right service; fixed,
/// the module has no error (docs/decisions/0082).
#[test]
fn pl1_the_language_server_checks_an_example_with_the_types_of_its_folder() {
    let Some((real, _)) = Real::bare() else {
        return;
    };
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples/acme.todo");
    for file in [
        "plugin.toml",
        "tsconfig.json",
        "webcyclone.d.ts",
        "src/main.ts",
        "src/marks.ts",
        "src/scan.ts",
    ] {
        real.write(file, &fs::read_to_string(example.join(file)).unwrap());
    }
    let scan = "src/scan.ts";
    let typo = real
        .text_of_file(scan)
        .replace("project.readDirectory(", "project.readDirectry(");
    real.write(scan, &typo);
    real.documents.open(scan);
    eventually(|| real.is_ready());
    let errors = || {
        let published = real.test.services.diagnostics.of(scan).into_iter();
        let found = published.flat_map(|published| published.diagnostics.to_vec());
        found
            .map(|diagnostic| diagnostic.message)
            .collect::<Vec<_>>()
    };
    eventually(|| {
        errors()
            .iter()
            .any(|message| message.contains("Did you mean 'readDirectory'?"))
    });
    let at = real.documents.after(scan, "await project.readDirect");
    let fix = TextEdit::new(webcyclone_core::api::text::Range::at(at), "o");
    real.documents.edit(scan, &[fix]);
    eventually(|| errors().is_empty());
}

/// Copies a folder of the repository.
fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// PL-1, AG-8, QA-2: each example of the SDK and the template, copied as it is, passes the compiler of TypeScript that
/// the language server is (`tsc -p .`, the pinned version): its own `tsconfig.json` and `webcyclone.d.ts` are all it
/// needs. The mistakes that the compiler must catch in them are checked by `scripts/check-plugin-sdk.sh`
/// (docs/decisions/0082).
#[test]
fn pl1_ag8_the_examples_and_the_template_pass_the_compiler_of_typescript() {
    let Some((real, package)) = Real::bare() else {
        return;
    };
    let tsc = package.join("lib/tsc");
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let examples = fs::read_dir(repository.join("plugins/examples")).unwrap();
    let mut folders: Vec<PathBuf> = examples.map(|entry| entry.unwrap().path()).collect();
    folders.sort();
    folders.push(repository.join("plugin-sdk/template"));
    assert!(folders.len() >= 4, "{folders:?}");
    for folder in folders {
        let name = folder.file_name().unwrap().to_owned();
        let copy = real.root.join(&name);
        copy_folder(&folder, &copy);
        let checked = std::process::Command::new(&tsc)
            .args(["-p", "."])
            .current_dir(&copy)
            .output()
            .expect("tsc runs");
        let said = String::from_utf8_lossy(&checked.stdout);
        assert!(checked.status.success(), "{}: {said}", folder.display());
    }
}
