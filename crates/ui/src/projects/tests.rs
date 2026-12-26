//! The windows of the program (UI-8, REL-3, SEC-2, stage S, docs/decisions/0164). `main` tests them in
//! `crates/app/tests/application/{projects,project_windows,trust}.rs` and `crates/app/tests/restore/`; what is not here
//! and why is in `docs/plans/stage-s/report-windows.md`.

use std::path::{Path, PathBuf};

use rune::Runtime;
use webcyclone_core::api::text::Position;

use super::{
    desk::{Desk, Directory, Person, Window, cards},
    plugin::*,
    *,
};
use crate::{
    editor,
    testing::{click, element, element_text},
    window::State,
};

mod disk;
mod files;
mod history;
mod leaving;
mod marks;
mod new;
mod opening;
mod restoring;
mod together;
mod trust;
mod waiting;
mod where_to;

/// Three projects, each with `f.ts` of three lines.
fn three() -> [Directory; 3] {
    ["a", "b", "c"].map(|name| Directory::new(name).file("f.ts", "let a;\nlet b;\nlet c;\n"))
}

fn roots(projects: &[Directory]) -> Vec<PathBuf> {
    let roots = projects.iter().map(|project| project.root().to_owned());
    roots.collect()
}

/// The tabs of a window with their carets, and the one in front.
fn tabs(rt: &Runtime<State>) -> (Vec<(String, Position)>, Option<String>) {
    let tabs = rt.state.editor.tabs.iter();
    let tabs = tabs.map(|tab| (tab.name.clone(), editor::caret_of(tab)));
    let front = rt.state.editor.front().map(|tab| tab.name.clone());
    (tabs.collect(), front)
}

fn put_caret(rt: &mut Runtime<State>, line: u32, character: u32) {
    rt.update(move |s, _| {
        let front = s.editor.front().expect("a tab").id;
        editor::put_caret(&mut s.editor, front, Position::new(line, character));
    });
}

/// What the window says about a project that waits.
fn waiting(window: &Window) -> Option<String> {
    window.rt.find(WAITING_ID)?;
    element_text(&window.rt, WAITING_ID)
}

fn messages(rt: &Runtime<State>) -> Vec<String> {
    let errors = cards(rt).into_iter();
    errors
        .map(|error| format!("{}: {} {}", error.place, error.message, error.fix))
        .collect()
}
