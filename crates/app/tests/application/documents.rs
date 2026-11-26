//! The layer of documents in the whole application (ED-5): saving, closing, the disk.

use gpui_kit::TestAppContext;

use crate::support::{FILE, Profile};

#[gpui_kit::test]
fn ed5_save_writes_the_text_of_the_document(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_file(FILE);
    running.type_text("// mine\n");
    let documents = running.documents();
    assert!(documents[0].2, "{documents:?}");
    running.app.runner.run("editor.save", &running.context());
    running.settle();
    let on_disk = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(on_disk, "// mine\nlet a;\n");
}
