//! The highlighting level of a file (E57, ED-110, NV-108, docs/decisions/0177): how much of the colors and of the problems
//! its text shows. It is about one file while the window is open; the windows Problems and the checks stay as they are.

use std::collections::HashMap;

use rust_i18n::t;
use webcyclone_core::api::diagnostics::Severity;

use super::lists;
use crate::{
    editor::{
        Editor, language,
        menu::view::{List, open_list},
        splits,
    },
    window::State,
};

pub const HIGHLIGHTING_LEVEL: &str = "editor.highlighting-level";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Neither the colors of the code nor the problems.
    None,
    /// The colors of the code.
    Syntax,
    /// The errors too.
    Essential,
    #[default]
    All,
}

/// The levels with the ids of their rows, from the least one.
pub(in crate::editor) const LEVELS: [(Level, &str); 4] = [
    (Level::None, "level-none"),
    (Level::Syntax, "level-syntax"),
    (Level::Essential, "level-essential"),
    (Level::All, "level-all"),
];

impl Level {
    const fn shows(self, severity: Severity) -> bool {
        match self {
            Self::None | Self::Syntax => false,
            Self::Essential => matches!(severity, Severity::Error),
            Self::All => true,
        }
    }

    pub(in crate::editor) fn title(self) -> String {
        match self {
            Self::None => t!("editor.kinds.level.none"),
            Self::Syntax => t!("editor.kinds.level.syntax"),
            Self::Essential => t!("editor.kinds.level.essential"),
            Self::All => t!("editor.kinds.level.all"),
        }
        .into_owned()
    }
}

/// The levels the person chose, by the names of the documents.
#[derive(Debug, Default)]
pub struct Levels(HashMap<String, Level>);

impl Levels {
    pub fn of(&self, name: &str) -> Level {
        self.0.get(name).copied().unwrap_or_default()
    }

    /// A file has another name: its level stays.
    pub fn moved(&mut self, from: &str, to: &str) {
        if let Some(level) = self.0.remove(from) {
            self.0.insert(to.to_owned(), level);
        }
    }
}

/// Whether the text of a document shows its problems of a severity.
pub(in crate::editor) fn shows(editor: &Editor, name: &str, severity: Severity) -> bool {
    editor.parts.kinds.levels.of(name).shows(severity)
}

/// Whether the text of a document has the colors of its language.
pub(in crate::editor) fn has_colors(editor: &Editor, name: &str) -> bool {
    editor.parts.kinds.levels.of(name) != Level::None
}

/// The list of the levels; `false`: there is no text in front.
pub(super) fn choose(s: &mut State) -> bool {
    let Some(tab) = s.editor.front() else {
        return false;
    };
    let now = s.editor.parts.kinds.levels.of(&tab.name);
    let lines = LEVELS.map(|(level, id)| lists::row(id.to_owned(), level.title(), level == now));
    let list = List {
        lines: lines.to_vec(),
        line: now as usize,
        over: None,
        chosen: Some(|s, id| {
            if let Some((level, _)) = LEVELS.iter().find(|(_, row)| *row == id) {
                set(&mut s.editor, *level);
            }
            true
        }),
    };
    open_list(s, list);
    true
}

/// The file in front has another level: the list and the corner over the text (E17) say so.
pub(in crate::editor) fn set(editor: &mut Editor, level: Level) {
    let Some(name) = editor.front().map(|tab| tab.name.clone()) else {
        return;
    };
    editor.parts.kinds.levels.0.insert(name.clone(), level);
    language::problems::mark(editor);
    splits::tabs::diagnosed(editor, |tab| tab == name);
    editor.dirty = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e57_a_level_shows_what_the_one_before_it_does_and_more() {
        let severities = [
            Severity::Error,
            Severity::Warning,
            Severity::Information,
            Severity::Hint,
        ];
        let shown = LEVELS.map(|(level, _)| severities.map(|severity| level.shows(severity)));
        assert_eq!(shown[0], [false; 4]);
        assert_eq!(shown[1], [false; 4]);
        assert_eq!(shown[2], [true, false, false, false]);
        assert_eq!(shown[3], [true; 4]);
        for (at, (level, _)) in LEVELS.iter().enumerate() {
            assert_eq!(*level as usize, at, "the line of the list");
        }
    }
}
