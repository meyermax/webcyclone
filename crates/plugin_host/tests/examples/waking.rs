//! PL-3, QA-2 (docs/decisions/0090, review B, finding B-2): an example woken by a document reads the state when it
//! wakes, and hears that events were lost: the event that woke it waits for it no longer than 40 ms.

use super::{lines::published, *};

/// PL-3, QA-2: `acme.no-console` checks the documents that are open when it wakes — the ones opened before the first
/// frame of the window too, whose events woke it after the frame and never reached it.
#[test]
fn pl3_qa2_the_diagnostics_example_checks_the_documents_open_when_it_wakes() {
    let files = [
        ("a.ts", "let a = 1;\nconsole.log(a);\n"),
        ("b.ts", "console.log(1);\n"),
    ];
    let world = World::with_opened(&["acme.no-console"], &files, &["a.ts", "b.ts"]);
    let deadline = Instant::now() + Duration::from_secs(60);
    while published(&world, "a.ts") != [1] || published(&world, "b.ts") != [0] {
        assert!(
            Instant::now() < deadline,
            "the documents open when the plugin woke are not checked: a.ts {:?}, b.ts {:?}; told {:?}",
            published(&world, "a.ts"),
            published(&world, "b.ts"),
            world.told()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// PL-3, QA-2: `acme.no-console` installed while a document of its languages is open is woken by it with no event of
/// the document — that came before the plugin was there — and checks it at its top level.
#[test]
fn pl3_qa2_the_diagnostics_example_installed_later_checks_the_documents_open() {
    let files = [("a.ts", "let a = 1;\nconsole.log(a);\n")];
    let world = World::with(&[], &files);
    world.test.documents.open("a.ts");
    copy_folder(
        &source_of("acme.no-console"),
        &world.folder("acme.no-console"),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while published(&world, "a.ts") != [1] {
        assert!(
            Instant::now() < deadline,
            "the document open when the plugin was installed is not checked: {:?}; {:?}; told {:?}",
            published(&world, "a.ts"),
            world.status("acme.no-console"),
            world.told()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
