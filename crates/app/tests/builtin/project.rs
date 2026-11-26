//! The service `project` on the real disk.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    task::{Context, Poll, Waker},
};

use gpui_kit::TestAppContext;
use webcyclone_core::{
    LocalProject,
    api::{
        BoxFuture,
        errors::ApiError,
        project::{DirectoryEntry, EntryKind, Project},
    },
};

use crate::{
    gpui_runtime::GpuiRuntime,
    support::{HeldTasks, directory},
};

fn project(root: &Path, cx: &mut TestAppContext) -> LocalProject {
    LocalProject::new(root, Arc::new(GpuiRuntime(cx.executor()))).unwrap()
}

/// `name: kind`, sorted: the service has no order of its own.
async fn read(project: &LocalProject, path: &str) -> Result<Vec<String>, ApiError> {
    let entries = project.read_directory(path.into()).await?;
    let described = entries.into_iter().map(|entry| {
        let DirectoryEntry {
            name,
            kind,
            symbolic_link,
        } = entry;
        let link = if symbolic_link { " link" } else { "" };
        format!("{name}: {kind:?}{link}")
    });
    let mut described: Vec<_> = described.collect();
    described.sort();
    Ok(described)
}

/// The error, which must tell what a person or an agent needs to act (AG-6).
async fn read_error(project: &LocalProject, path: &str) -> ApiError {
    let error = read(project, path).await.unwrap_err();
    let root = project.paths().root().display().to_string();
    assert!(error.place.contains(&root), "{error}");
    assert!(error.place.contains(path), "{error}");
    for text in [&error.message, &error.expected, &error.fix] {
        assert!(!text.is_empty(), "{error}");
    }
    error
}

#[gpui_kit::test]
async fn ar4_a_directory_is_read_without_what_is_inside_its_directories(cx: &mut TestAppContext) {
    let root = directory(&["b.ts", "src/lib/deep.ts", "src/A.ts", ".hidden", "empty/"]);
    let project = project(root.path(), cx);

    let top = [".hidden: File", "b.ts: File", "empty: Directory"];
    let top = [top.as_slice(), &["src: Directory"]].concat();
    assert_eq!(read(&project, "").await.unwrap(), top);
    let nested = read(&project, "src").await.unwrap();
    assert_eq!(nested, ["A.ts: File", "lib: Directory"]);
    let deep = read(&project, "src/lib").await.unwrap();
    assert_eq!(deep, ["deep.ts: File"]);
    assert_eq!(read(&project, "empty").await.unwrap(), [""; 0]);
}

/// PL-9: what is neither a file nor a directory has a kind of its own.
#[cfg(unix)]
#[gpui_kit::test]
async fn pl9_a_socket_is_neither_a_file_nor_a_directory(cx: &mut TestAppContext) {
    let root = directory(&[]);
    let _socket = std::os::unix::net::UnixListener::bind(root.path().join("socket")).unwrap();
    let entries = read(&project(root.path(), cx), "").await.unwrap();
    assert_eq!(entries, ["socket: Other"]);
}

#[cfg(unix)]
#[gpui_kit::test]
async fn pl9_a_symbolic_link_has_the_kind_of_what_it_leads_to(cx: &mut TestAppContext) {
    use std::os::unix::fs::symlink;

    let root = directory(&["file.ts", "src/a.ts"]);
    let link = |target: &str, name: &str| symlink(target, root.path().join(name)).unwrap();
    link("file.ts", "to-file");
    link("src", "to-directory");
    link("to-directory", "to-link");
    link("nowhere", "broken");
    link("ring-2", "ring-1");
    link("ring-1", "ring-2");
    let project = project(root.path(), cx);

    let expected = [
        "broken: Other link",
        "file.ts: File",
        "ring-1: Other link",
        "ring-2: Other link",
        "src: Directory",
        "to-directory: Directory link",
        "to-file: File link",
        "to-link: Directory link",
    ];
    assert_eq!(read(&project, "").await.unwrap(), expected);
    // A link is read like a directory, under its own name.
    assert_eq!(read(&project, "to-link").await.unwrap(), ["a.ts: File"]);
    let error = read_error(&project, "broken").await;
    assert_eq!(error.code, "project.not-found");
    let error = read_error(&project, "ring-1").await;
    assert_eq!(error.code, "project.unreadable");
}

/// docs/decisions/0012: a link the user has in the project is followed wherever it leads, as in a
/// file manager. Only the path itself must stay inside the project.
#[cfg(unix)]
#[gpui_kit::test]
async fn pl9_a_symbolic_link_out_of_the_project_is_followed(cx: &mut TestAppContext) {
    use std::os::unix::fs::symlink;

    let outside = directory(&["package/index.js"]);
    let root = directory(&["node_modules/"]);
    let package = outside.path().join("package");
    symlink(&package, root.path().join("node_modules/package")).unwrap();
    symlink(package.join("index.js"), root.path().join("index.js")).unwrap();
    symlink(root.path(), root.path().join("self")).unwrap();
    let project = project(root.path(), cx);

    let top = [
        "index.js: File link",
        "node_modules: Directory",
        "self: Directory link",
    ];
    assert_eq!(read(&project, "").await.unwrap(), top);
    let packages = read(&project, "node_modules").await.unwrap();
    assert_eq!(packages, ["package: Directory link"]);
    let files = read(&project, "node_modules/package").await.unwrap();
    assert_eq!(files, ["index.js: File"]);
    // A link to a directory above it is read one level at a time like everything else.
    let again = read(&project, "self/self/node_modules").await.unwrap();
    assert_eq!(again, ["package: Directory link"]);
}

/// A name that is not Unicode cannot be a string of the API. APFS does not have such names.
#[cfg(all(unix, not(target_os = "macos")))]
#[gpui_kit::test]
async fn pl9_an_entry_whose_name_is_not_unicode_is_left_out(cx: &mut TestAppContext) {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

    let root = directory(&["a.ts"]);
    fs::write(root.path().join(OsStr::from_bytes(b"\xff.ts")), "").unwrap();
    let entries = read(&project(root.path(), cx), "").await.unwrap();
    assert_eq!(entries, ["a.ts: File"]);
}

#[gpui_kit::test]
async fn pl9_a_path_that_leaves_the_project_is_an_error(cx: &mut TestAppContext) {
    let root = directory(&["project/src/a.ts", "secret.txt"]);
    let project = project(&root.path().join("project"), cx);
    let absolute = root.path().to_str().unwrap();
    for path in [
        "..",
        "../",
        "src/../..",
        "../project",
        "/",
        "/etc",
        absolute,
    ] {
        let error = read_error(&project, path).await;
        assert_eq!(error.code, "project.outside-root", "{path}");
        assert_eq!(project.resolve(path), Err(error), "{path}");
    }
}

#[gpui_kit::test]
async fn pl9_a_path_is_names_joined_with_slashes(cx: &mut TestAppContext) {
    let root = directory(&["src/lib/a.ts", "..data/a.ts", "a b/ü/a.ts"]);
    let project = project(root.path(), cx);
    for path in [
        ".",
        "./src",
        "src/",
        "src//lib",
        "src/.",
        "src/./lib",
        "src/..",
        "src/../src",
        "sr\0c",
    ] {
        let error = read(&project, path).await.unwrap_err();
        assert_eq!(error.code, "project.invalid-path", "{path:?}");
        assert!(error.place.contains(path), "{error}");
        assert_eq!(project.resolve(path), Err(error), "{path:?}");
    }
    for path in ["src/lib", "..data", "a b/ü"] {
        assert_eq!(
            read(&project, path).await.unwrap(),
            ["a.ts: File"],
            "{path}"
        );
        let resolved = project.resolve(path).unwrap();
        assert_eq!(resolved, root.path().join(path));
    }
    assert_eq!(project.resolve("").unwrap(), root.path());
    // The disk is not asked.
    let missing = project.resolve("no/such.ts").unwrap();
    assert_eq!(missing, root.path().join("no/such.ts"));
}

/// The separator of the API is `/` on every platform, `\` is a character of a name.
#[cfg(unix)]
#[gpui_kit::test]
async fn pl9_a_backslash_is_a_part_of_a_name(cx: &mut TestAppContext) {
    let root = directory(&[r"a\b/c.ts"]);
    let entries = read(&project(root.path(), cx), r"a\b").await.unwrap();
    assert_eq!(entries, ["c.ts: File"]);
}

#[gpui_kit::test]
async fn ag6_a_directory_that_cannot_be_read_is_an_error_with_a_code(cx: &mut TestAppContext) {
    let root = directory(&["a.ts"]);
    let project = project(root.path(), cx);
    for (path, code) in [
        ("no", "project.not-found"),
        ("no/such", "project.not-found"),
        ("a.ts", "project.not-a-directory"),
        ("a.ts/b", "project.not-a-directory"),
    ] {
        assert_eq!(read_error(&project, path).await.code, code, "{path}");
    }
    // The root is checked when it is read, not when the project is opened.
    drop(root);
    assert_eq!(read_error(&project, "").await.code, "project.not-found");
}

#[cfg(unix)]
#[gpui_kit::test]
async fn ag6_a_directory_the_user_may_not_read_is_an_error_of_its_own(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let root = directory(&["closed/a.ts"]);
    let closed = root.path().join("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    let project = project(root.path(), cx);
    let error = read_error(&project, "closed").await;
    assert_eq!(error.code, "project.access-denied");
    // It does not spoil the directory it is in.
    assert_eq!(read(&project, "").await.unwrap(), ["closed: Directory"]);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
}

#[gpui_kit::test]
async fn pl9_the_root_is_an_absolute_path(cx: &mut TestAppContext) {
    let root = directory(&[]);
    let text = root.path().to_str().unwrap();
    // Without symbolic links, such as the one to the temporary directory on macOS.
    let real = root.path().canonicalize().unwrap();
    for given in [text.to_owned(), format!("{text}/"), format!("{text}/.")] {
        let found = project(Path::new(&given), cx).root().await;
        assert_eq!(Path::new(&found), real, "{given}");
    }
    let here = std::env::current_dir().unwrap();
    let relative = project(Path::new("some/app"), cx).root().await;
    assert_eq!(
        PathBuf::from(relative),
        here.join("some/app"),
        "there is none"
    );
    let this = project(Path::new("."), cx).root().await;
    assert_eq!(PathBuf::from(this), here.canonicalize().unwrap());

    let runtime = Arc::new(GpuiRuntime(cx.executor()));
    let error = LocalProject::new(Path::new(""), runtime).err().unwrap();
    assert_eq!(error.code, "project.invalid-root");
}

fn poll<T>(future: &mut BoxFuture<'_, T>) -> Poll<T> {
    future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
}

/// The reading is a task of the runtime: whoever asks does not touch the disk and only waits.
#[test]
fn ar4_whoever_asks_for_a_directory_does_not_read_it() {
    let root = directory(&["before.ts"]);
    let runtime = Arc::new(HeldTasks::default());
    let project = LocalProject::new(root.path(), runtime.clone()).unwrap();

    let mut answer = project.read_directory(String::new());
    assert!(poll(&mut answer).is_pending());
    // Nothing was read yet: what appears now is in the answer.
    fs::write(root.path().join("after.ts"), "").unwrap();
    let mut task = runtime.0.lock().unwrap().pop().expect("a task");
    assert!(poll(&mut task).is_ready());
    let Poll::Ready(Ok(entries)) = poll(&mut answer) else {
        panic!("the answer is there");
    };
    let mut names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["after.ts", "before.ts"]);
    assert!(entries.iter().all(|entry| entry.kind == EntryKind::File));
}

/// REL-1: an answer comes even if the runtime drops its tasks, which it does when the application
/// quits.
#[test]
fn rel1_a_reading_the_runtime_dropped_is_an_error() {
    let root = directory(&[]);
    let runtime = Arc::new(HeldTasks::default());
    let project = LocalProject::new(root.path(), runtime.clone()).unwrap();
    let mut answer = project.read_directory(String::new());
    assert!(poll(&mut answer).is_pending());
    runtime.0.lock().unwrap().clear();
    let Poll::Ready(Err(error)) = poll(&mut answer) else {
        panic!("the answer is there");
    };
    assert_eq!(error.code, "call.cancelled");
}

/// A path that is wrong costs nothing: no task is started for it.
#[test]
fn ar4_the_disk_is_not_touched_for_a_wrong_path() {
    let runtime = Arc::new(HeldTasks::default());
    let project = LocalProject::new(Path::new("/work/app"), runtime.clone()).unwrap();
    for path in ["..", "/etc", "a//b"] {
        assert!(poll(&mut project.read_directory(path.into())).is_ready());
    }
    assert!(runtime.0.lock().unwrap().is_empty());
}
