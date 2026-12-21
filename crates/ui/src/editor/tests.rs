//! The tests of the station of this module run here: on `rune::Runtime` without a window, with the core on a temporary
//! project (`crate::testing`). The sample below is R0's: it shows how such a test starts.

use crate::{
    testing::{TestProject, headless, wait_until},
    window::State,
};
use webcyclone_core::testing::wait;

use crate::testing::settle;

/// RU-5: the layer of documents of the project has the side of the editor; while no document is open an edit of one is
/// refused as an edit of a document that is not open, and saving nothing is done at once.
#[test]
fn ru5_the_layer_of_documents_has_the_side_of_the_editor() {
    let project = TestProject::new().file("src/a.ts", "let a = 1;\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 1);
    assert!(rt.find("editors").is_some(), "the central island");
    let editors = super::editors();
    assert_eq!(wait(editors.save(Vec::new())), Ok(()));
    let refused = wait(editors.save(vec!["src/a.ts".into()])).unwrap_err();
    assert_eq!(refused.code, "documents.not-open");
}
