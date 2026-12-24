//! What a file is and what may be done to it: the files of libraries, pictures, the indentation, the type a person chose
//! (E22, E49, E52, E57).

use std::sync::Arc;

use super::Part;
use crate::{
    editor::kinds::{
        commands,
        foreign::Allowed,
        level::{self, Levels},
        lock::{self, Locked},
        protection,
        types::Chosen,
    },
    settings_window::OpenFile,
};

/// What the part keeps for the window.
pub struct InWindow {
    /// The files that are not the person's own and may be changed (E22), and the question about one.
    pub allowed: Allowed,
    pub asking: Option<protection::Asking>,
    /// The languages the person chose for files (E52).
    pub chosen: Chosen,
    /// How much the texts show, and the files the disk does not let be written (E57).
    pub levels: Levels,
    pub locked: Locked,
    /// Open in External Editor (E49); the tests put another one here.
    pub open_outside: OpenFile,
}

impl Default for InWindow {
    fn default() -> Self {
        Self {
            allowed: Allowed::default(),
            asking: None,
            chosen: Chosen::default(),
            levels: Levels::default(),
            locked: Locked::default(),
            open_outside: Arc::new(|file, project| {
                // The person sees that nothing opened.
                let _ = webcyclone_core::open_with_the_system(file, project);
            }),
        }
    }
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "kinds",
    strings: include_str!("../../../locales/editor/kinds.en.toml"),
    contributions: commands::contributions,
    run: |s, command, _, _| commands::run(s, command),
    key: protection::key,
    opened: |editor, id| {
        if let (Some(link), Some(tab)) = (&editor.link, editor.tab(id)) {
            lock::look(link, tab.name.clone());
        }
    },
    field: |s, tab, field| {
        let field = field.read_only(protection::is_protected(&s.editor, &tab.name));
        match level::has_colors(&s.editor, &tab.name) {
            true => field,
            false => field.language_opt(None::<String>),
        }
    },
    overlay: |s, _| protection::overlay(s).into_iter().collect(),
    ..Part::NONE
};
