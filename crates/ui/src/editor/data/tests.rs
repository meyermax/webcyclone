//! The files beside the code in the window (L1).

use rune::Runtime;

use crate::{
    editor::tests::{front_text, open, run, typed, window},
    testing::{TestProject, settle},
    window::State,
};

fn put_caret(rt: &mut Runtime<State>, at: usize) {
    rt.update(move |s, _| {
        let id = s.editor.front.unwrap();
        s.editor.tab_mut(id).unwrap().edit.set_caret(at);
        s.editor.touched();
    });
    settle(rt, 2);
}

fn comment(rt: &mut Runtime<State>) {
    run(rt, "editor.comment-line", Vec::new());
    settle(rt, 3);
}

/// LG-001: a file beside the code has its language when it opens, and the comments and the quotes of it. In a component
/// the script and the styles have their own ones.
#[test]
fn l1_lg001_the_files_beside_the_code_are_typed_as_their_language() {
    let vue = "<p>a</p>\n<script lang=\"ts\">\nlet b;\n</script>\n";
    let project = TestProject::new()
        .file("api/.env.local", "KEY=1\n")
        .file("App.vue", vue)
        .file("ci.yml", "a: \n");
    let mut rt = window(&project);
    let language = |rt: &Runtime<State>| rt.state.editor.front().unwrap().language.clone();

    open(&mut rt, "api/.env.local");
    assert_eq!(language(&rt), "dotenv");
    comment(&mut rt);
    assert_eq!(front_text(&rt), "# KEY=1\n");

    open(&mut rt, "ci.yml");
    assert_eq!(language(&rt), "yaml");
    put_caret(&mut rt, 3);
    typed(&mut rt, "'");
    assert_eq!(front_text(&rt), "a: ''\n");

    open(&mut rt, "App.vue");
    assert_eq!(language(&rt), "vue");
    put_caret(&mut rt, vue.find("let").unwrap());
    comment(&mut rt);
    assert!(
        front_text(&rt).contains("\n// let b;\n"),
        "{}",
        front_text(&rt)
    );
    put_caret(&mut rt, 1);
    comment(&mut rt);
    assert!(
        front_text(&rt).starts_with("<!-- <p>a</p> -->\n"),
        "{}",
        front_text(&rt)
    );
}
