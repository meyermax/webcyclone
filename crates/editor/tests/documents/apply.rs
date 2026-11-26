//! `documents.apply` on the real editors (PL-7): several files at once, all or nothing, one step of undo,
//! a call that is dropped.

use gpui_kit::{TestAppContext, component::input::Undo};
use webcyclone_core::api::{
    documents::{DocumentEdits, DocumentEvent, Documents as _},
    project::{ChangeKind, FileChange, ProjectEvent},
    text::{Position, Range, TextEdit},
};

use crate::desk::{self, Desk, Heard, result};

const A: &str = "let user = 1;\r\nuser++;\r\n";
const B: &str = "// 👋\nexport { user };\n";
const C: &str = "import { user } from './a';\nuse(user);\n";

fn at(line: u32, character: u32, length: u32) -> Range {
    Range::new(
        Position::new(line, character),
        Position::new(line, character + length),
    )
}

fn rename(desk: &Desk, versions: (Option<u32>, Option<u32>)) -> Vec<DocumentEdits> {
    let c = desk.path("c.ts").to_string_lossy().into_owned();
    vec![
        DocumentEdits {
            path: "a.ts".into(),
            version: versions.0,
            edits: vec![
                TextEdit::new(at(0, 4, 4), "client"),
                TextEdit::new(at(1, 0, 4), "client"),
            ],
        },
        DocumentEdits {
            path: "b.ts".into(),
            version: versions.1,
            edits: vec![TextEdit::new(at(1, 9, 4), "client")],
        },
        // Not open, by its absolute path; the new text has other line breaks than the file.
        DocumentEdits {
            path: c,
            version: None,
            edits: vec![
                TextEdit::new(at(0, 9, 4), "client"),
                TextEdit::new(at(1, 4, 4), "client\r\n/* moved */"),
            ],
        },
    ]
}

fn apply(desk: &Desk, edits: Vec<DocumentEdits>, cx: &mut TestAppContext) -> Result<(), String> {
    let documents = desk.documents.clone();
    let applied = result(async move { documents.apply(edits).await }, cx);
    desk.settle(cx);
    applied.map_err(|error| error.code)
}

fn version(desk: &Desk, name: &str) -> u32 {
    desk.documents.text(name.into()).unwrap().version
}

fn open(cx: &mut TestAppContext) -> Desk {
    let desk = desk::open(
        &[
            ("a.ts", A.as_bytes()),
            ("b.ts", B.as_bytes()),
            ("c.ts", C.as_bytes()),
        ],
        cx,
    );
    desk.set_autosave(false, cx);
    desk.open_file("a.ts", cx);
    desk.open_file("b.ts", cx);
    desk.take();
    desk
}

#[gpui_kit::test]
fn pl7_three_files_two_open_and_one_not_change_together_and_undo_takes_all_back(
    cx: &mut TestAppContext,
) {
    let desk = open(cx);
    let versions = (Some(version(&desk, "a.ts")), Some(version(&desk, "b.ts")));
    apply(&desk, rename(&desk, versions), cx).unwrap();
    assert_eq!(desk.text("a.ts", cx), "let client = 1;\nclient++;\n");
    assert_eq!(desk.text("b.ts", cx), "// 👋\nexport { client };\n");
    assert_eq!(
        desk.disk("c.ts"),
        b"import { client } from './a';\nuse(client\n/* moved */);\n"
    );
    assert!(desk.is_modified("a.ts", cx), "open ones stay unsaved");
    assert_eq!(desk.disk("a.ts"), A.as_bytes());
    let heard = desk.take();
    let changed: Vec<_> = heard
        .iter()
        .filter_map(|heard| match heard {
            Heard::Document(DocumentEvent::Changed(change)) => Some(change.path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(changed, ["a.ts", "b.ts"]);
    assert!(
        heard.contains(&Heard::Project(ProjectEvent::FilesChanged(vec![
            FileChange {
                path: "c.ts".into(),
                kind: ChangeKind::Changed,
            }
        ])))
    );

    // Undo in one file takes the change back in all of them.
    desk.open_file("b.ts", cx);
    desk.update(cx, |window, cx| window.dispatch_action(Box::new(Undo), cx));
    desk.settle(cx);
    assert_eq!(desk.text("b.ts", cx), B);
    assert_eq!(desk.text("a.ts", cx), A.replace("\r\n", "\n"));
    assert_eq!(desk.disk("c.ts"), C.as_bytes());
    assert_eq!(desk.messages(cx), [""; 0]);
}

#[gpui_kit::test]
fn pl7_undo_leaves_the_files_that_changed_since_and_says_which(cx: &mut TestAppContext) {
    let desk = open(cx);
    let versions = (Some(version(&desk, "a.ts")), Some(version(&desk, "b.ts")));
    apply(&desk, rename(&desk, versions), cx).unwrap();
    desk.type_after("a.ts", "client++;", " // mine", cx);
    std::fs::write(desk.path("c.ts"), "changed by somebody\n").unwrap();
    desk.open_file("b.ts", cx);
    desk.update(cx, |window, cx| window.dispatch_action(Box::new(Undo), cx));
    desk.settle(cx);
    assert_eq!(desk.text("b.ts", cx), B);
    assert_eq!(
        desk.text("a.ts", cx),
        "let client = 1;\nclient++; // mine\n"
    );
    assert_eq!(desk.disk("c.ts"), b"changed by somebody\n");
    let messages = desk.messages(cx);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("a.ts, c.ts"), "{messages:?}");
}

#[gpui_kit::test]
fn pl7_nothing_is_changed_when_a_version_is_another_one(cx: &mut TestAppContext) {
    let desk = open(cx);
    let versions = (Some(version(&desk, "a.ts")), Some(version(&desk, "b.ts")));
    desk.type_after("b.ts", "👋", "!", cx);
    assert_eq!(
        apply(&desk, rename(&desk, versions), cx),
        Err("documents.stale".into())
    );
    assert_eq!(desk.text("a.ts", cx), A.replace("\r\n", "\n"));
    assert_eq!(
        desk.disk("c.ts"),
        C.as_bytes(),
        "the disk is taken back or not touched"
    );
    // Without versions: the text on the disk, but b.ts has changes that are not saved.
    let on_disk = apply(&desk, rename(&desk, (None, None)), cx);
    assert_eq!(on_disk, Err("documents.stale".into()));
    assert_eq!(desk.disk("c.ts"), C.as_bytes());
}

#[gpui_kit::test]
fn pl7_edits_are_made_when_nobody_waits_for_them(cx: &mut TestAppContext) {
    let desk = open(cx);
    let versions = (Some(version(&desk, "a.ts")), Some(version(&desk, "b.ts")));
    drop(desk.documents.apply(rename(&desk, versions)));
    desk.settle(cx);
    assert_eq!(desk.text("b.ts", cx), "// 👋\nexport { client };\n");
    assert_eq!(
        desk.disk("c.ts"),
        b"import { client } from './a';\nuse(client\n/* moved */);\n"
    );
}

/// A formatter that has nothing to change answers with edits that make the same text.
#[gpui_kit::test]
fn pl7_edits_that_change_nothing_hide_no_later_change(cx: &mut TestAppContext) {
    let desk = open(cx);
    let version = version(&desk, "b.ts");
    let same = DocumentEdits {
        path: "b.ts".into(),
        version: Some(version),
        edits: vec![TextEdit::new(at(1, 9, 4), "user")],
    };
    apply(&desk, vec![same], cx).unwrap();
    assert_eq!(desk.take_documents(), []);
    desk.type_after("b.ts", "👋", "!", cx);
    let heard = desk.take_documents();
    let changes = heard
        .iter()
        .filter(|event| matches!(event, DocumentEvent::Changed(_)));
    assert_eq!(changes.count(), 1, "{heard:?}");
    assert_eq!(desk.snapshot("b.ts"), B.replace("👋", "👋!"));
}
