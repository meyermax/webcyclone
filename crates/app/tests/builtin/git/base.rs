//! The base of a file (`vcs-handler.base`, GIT-1): the text of HEAD in the form of the working tree, `none`
//! where there are no marks, and `bases-changed` after what moves HEAD.

use std::sync::atomic::Ordering;

use super::support::{Fixture, Start, start, write};

/// GIT-1: the bytes of HEAD as `git cat-file --filters` gives them: the line breaks of the working tree, the
/// Cyrillic text, the short id of HEAD.
#[test]
fn git1_the_base_is_head_in_the_form_of_the_working_tree() {
    let fixture = Fixture::new();
    let root = fixture.repository("bases");
    write(
        &root.join(".gitattributes"),
        "*.crlf eol=crlf\n*.bin binary\n",
    );
    write(&root.join("windows.crlf"), "первая\nвторая\n");
    write(&root.join("plain.ts"), "export const a = 1;\n");
    std::fs::write(root.join("image.bin"), b"PNG\0\x01\x02").unwrap();
    write(&root.join("ignored.log"), "log\n");
    write(&root.join(".gitignore"), "*.log\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "bases"]);
    write(&root.join("plain.ts"), "export const a = 2;\n");
    write(&root.join("staged.ts"), "new\n");
    fixture.git(&root, &["add", "staged.ts"]);
    write(&root.join("untracked.ts"), "untracked\n");
    write(&root.join("other.log"), "ignored\n");
    std::fs::remove_file(root.join("a.txt")).unwrap();

    let running = start(&root, Start::default());
    running.settled();
    let head = fixture.git(&root, &["rev-parse", "--short=7", "HEAD"]);
    let filtered = |path: &str| {
        let output = fixture.git_output(&root, &["cat-file", "--filters", &format!("HEAD:{path}")]);
        assert!(output.status.success());
        output.stdout
    };
    for path in ["windows.crlf", "plain.ts", "a.txt", ".gitattributes"] {
        let base = running
            .base(path)
            .unwrap()
            .unwrap_or_else(|| panic!("{path}"));
        assert_eq!(base.content, filtered(path), "{path}");
        assert_eq!(base.revision, head);
    }
    assert_eq!(
        running.base("windows.crlf").unwrap().unwrap().content,
        "первая\r\nвторая\r\n".as_bytes(),
        "the line breaks of the working tree"
    );
    let absolute = root.join("plain.ts");
    let by_absolute = running.base(absolute.to_str().unwrap()).unwrap().unwrap();
    assert_eq!(by_absolute.content, b"export const a = 1;\n");
    let staged = running
        .base("staged.ts")
        .unwrap()
        .expect("new in the index");
    assert!(staged.content.is_empty());
    for nothing in [
        "untracked.ts",
        "other.log",
        "image.bin",
        "no/such/file.ts",
        "/elsewhere/a.ts",
    ] {
        assert_eq!(running.base(nothing).unwrap(), None, "{nothing}");
    }
}

/// GIT-1: a commit, a switch of the branch, a reset: the core asks for the bases again.
#[test]
fn git1_the_bases_change_when_head_moves() {
    let fixture = Fixture::new();
    let root = fixture.repository("moves");
    let running = start(&root, Start::default());
    running.settled();
    let changed = || running.vcs.bases_changed.load(Ordering::SeqCst);
    let at_start = changed();
    assert!(at_start >= 1, "the repository was found");

    write(&root.join("a.txt"), "committed\n");
    fixture.git(&root, &["commit", "-q", "-am", "second"]);
    running.bases_changed_reach(at_start + 1);
    running.settled();
    assert_eq!(
        running.base("a.txt").unwrap().unwrap().content,
        b"committed\n"
    );

    fixture.git(&root, &["switch", "-q", "-c", "other", "HEAD~1"]);
    running.bases_changed_reach(at_start + 2);
    running.settled();
    assert_eq!(
        running.base("a.txt").unwrap().unwrap().content,
        b"one\ntwo\nthree\n"
    );

    // The same commit on another branch: nothing to ask again.
    let before = changed();
    fixture.git(&root, &["switch", "-q", "-c", "same"]);
    running.settled();
    std::thread::sleep(std::time::Duration::from_millis(300));
    running.settled();
    assert_eq!(changed(), before);
}

/// GIT-6: the annotations of the lines come with step 8; until then a clear error.
#[test]
fn git6_the_annotations_are_a_later_step() {
    use webcyclone_core::{api::vcs_handler::VcsHandler, testing::wait};

    let fixture = Fixture::new();
    let root = fixture.repository("annotations");
    let running = start(&root, Start::default());
    let error = wait(
        running
            .git
            .annotations(webcyclone_builtin_git::PROVIDER.into(), "a.txt".into()),
    )
    .unwrap_err();
    assert_eq!(error.code, "git.no-annotations", "{error:?}");
    assert!(error.message.contains("step 8"), "{error:?}");
}
