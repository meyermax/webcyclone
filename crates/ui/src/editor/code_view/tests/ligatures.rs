//! The signs a font joins, as the code is painted with them (E51).

use crate::{
    editor::tests::{open, window},
    testing::{TestProject, settle},
};

/// E51, ED-152: with the setting the text is drawn with the features that join its signs, a long one without them; without
/// it no text has them.
#[test]
fn e51_ed152_the_ligatures_of_a_text() {
    let features = |settings: &str, lines: usize| {
        let text = "a => b;\n".repeat(lines - 1);
        let project = TestProject::new().file("a.ts", &text).settings(settings);
        let mut rt = window(&project);
        open(&mut rt, "a.ts");
        settle(&mut rt, 2);
        let painted = rt.frame_snapshot(1. / 60.).snapshot;
        let of_the_code = painted.commands.iter().find_map(|command| match command {
            rune::PaintCommand::Text(run) if run.display.contains("=>") => Some(run.style.features),
            _ => None,
        });
        of_the_code.expect("the text is painted")
    };
    let on = "[editor]\nligatures = true\n";
    let joined = features(on, 2_000);
    assert!(
        joined.contains("'liga' 1") && joined.contains("'calt' 1"),
        "{joined}"
    );
    assert_eq!(features(on, 2_001), "");
    assert_eq!(features("", 10), "");
}
