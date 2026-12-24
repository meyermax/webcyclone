//! What holds for every part of the editors (docs/decisions/0175), and that a part gets what the editors promise it.

use std::{collections::BTreeSet, fs, path::Path};

use webcyclone_core::api::manifest::Contribution;

use super::PARTS;
use crate::editor::{
    edits,
    tests::{front_text, id_of, open, window},
};
use crate::testing::{TestProject, settle};

/// QA-4: each part has the strings of its own file, in tables under `editor.` that no other part and not the crate has:
/// the resource of the plugin is all of them together, and TOML has a table once.
#[test]
fn e0_qa4_the_strings_of_a_part_are_its_own() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    let mut names = BTreeSet::new();
    let mut tables: BTreeSet<String> = {
        let of_the_crate = fs::read_to_string(directory.join("en.toml")).unwrap();
        let of_the_crate: toml::Table = of_the_crate.parse().unwrap();
        let editor = of_the_crate["editor"].as_table().unwrap();
        editor.keys().cloned().collect()
    };
    for part in &PARTS {
        assert!(names.insert(part.name), "two parts `{}`", part.name);
        let file = directory.join(format!("editor/{}.en.toml", part.name));
        let text = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file:?}: {error}"));
        assert_eq!(part.strings, text, "{}", part.name);
        let strings: toml::Table = text.parse().unwrap();
        assert_eq!(strings.keys().collect::<Vec<_>>(), ["editor"], "{file:?}");
        for table in strings["editor"].as_table().unwrap().keys() {
            assert!(tables.insert(table.clone()), "{file:?}: `editor.{table}`");
        }
    }
    let files = fs::read_dir(directory.join("editor")).unwrap().count();
    assert_eq!(files, PARTS.len(), "a file of strings without a part");
}

/// AG-6: a part contributes commands and settings of the plugin `editor` only, and the window does its commands in the
/// keystroke that runs them.
#[test]
fn e0_a_part_contributes_to_the_plugin_of_the_editors() {
    for contribution in super::contributions() {
        let id = match &contribution {
            Contribution::Command(command) => {
                assert!(super::is_command(&command.id), "{}", command.id);
                assert!(crate::palettes::is_window_command(&command.id));
                &command.id
            }
            Contribution::Setting(setting) => &setting.key,
            _ => continue,
        };
        assert!(id.starts_with("editor."), "{id}");
    }
}

/// PL-7: the edits of a part are one step of undo with the caret where the part puts it, and a version of the document.
#[test]
fn e0_pl7_the_edits_of_a_part_are_one_step_of_undo() {
    let project = TestProject::new().file("a.ts", "one\ntwo\n");
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let id = id_of(&rt, "a.ts");
    let version = rt.state.editor.front().unwrap().version;
    rt.update(move |s, _| {
        let edits = [(0..0, "// ".to_owned()), (4..4, "// ".to_owned())];
        assert!(edits::make(&mut s.editor, id, &edits, Some((3, 6))));
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "// one\n// two\n");
    let tab = rt.state.editor.front().unwrap();
    assert_eq!((tab.edit.anchor, tab.edit.focus), (3, 6));
    assert!(tab.version > version && *tab.snapshot == *tab.edit.text);
    rt.update(move |s, _| {
        s.editor.tab_mut(id).unwrap().edit.undo();
        s.editor.touched();
    });
    settle(&mut rt, 2);
    assert_eq!(front_text(&rt), "one\ntwo\n");
    rt.update(move |s, _| {
        assert!(
            !edits::make(&mut s.editor, id, &[], Some((3, 3))),
            "nothing to do"
        );
        assert!(!edits::make(
            &mut s.editor,
            id + 1,
            &[(0..1, String::new())],
            None
        ));
    });
}
