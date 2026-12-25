//! The rows of Show Usages (N5): which usages are in the scope and have the letters that were typed, in the order of the
//! list. Without the window.

use std::{collections::HashMap, ops::Range, sync::Arc};

use rust_i18n::t;
use webcyclone_core::api::{languages::Location, positions::Lines};

/// Where the usages of the list are. The language server says all of them at once: a wider scope only shows more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    CurrentFile,
    OpenFiles,
    /// Without the packages the project depends on.
    #[default]
    Project,
    Everything,
}

impl Scope {
    /// In the order of the list, from the narrowest one.
    pub const ALL: [Self; 4] = [
        Self::CurrentFile,
        Self::OpenFiles,
        Self::Project,
        Self::Everything,
    ];

    pub fn title(self) -> String {
        match self {
            Self::CurrentFile => t!("show_usages.current_file"),
            Self::OpenFiles => t!("show_usages.open_files"),
            Self::Project => t!("show_usages.project"),
            Self::Everything => t!("show_usages.everything"),
        }
        .into_owned()
    }

    /// The scope that the keys of the command go to while the list is open.
    pub fn wider(self) -> Self {
        match self {
            Self::CurrentFile | Self::OpenFiles => Self::Project,
            Self::Project | Self::Everything => Self::Everything,
        }
    }
}

/// Whether a file belongs to a package or to the libraries of the system, not to the project: the core names a file out
/// of the project by its whole path.
pub fn is_of_a_library(path: &str) -> bool {
    let is_whole = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
    is_whole || path.split(['/', '\\']).any(|part| part == "node_modules")
}

/// A usage with its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The number of its place in what was found.
    pub place: usize,
    pub path: String,
    /// From 0.
    pub line: u32,
    /// The line without its indentation; empty while the file is not read.
    pub code: String,
    /// The usage in it, in bytes.
    pub mark: Range<usize>,
}

impl Row {
    pub fn name(&self) -> &str {
        let parts = self.path.rsplit(['/', '\\']);
        parts.into_iter().next().unwrap_or_default()
    }

    /// Whether the letters are in the name of the file or in the code.
    fn has(&self, letters: &str) -> bool {
        let text = format!("{} {} {}", self.name(), self.line + 1, self.code);
        text.to_lowercase().contains(letters)
    }
}

/// The rows of the places: the ones of the file `current` first, the other files by their paths, in each the places in
/// their order. `texts`: the files that were read.
pub fn rows(places: &[Location], texts: &HashMap<String, Arc<str>>, current: &str) -> Vec<Row> {
    let mut lines = HashMap::new();
    for (path, text) in texts {
        lines.insert(path.as_str(), (text, Lines::new(text)));
    }
    let row = |(place, location): (usize, &Location)| {
        let start = location.range.start;
        let shown = lines.get(location.path.as_str()).map(|(text, lines)| {
            let line = lines.line(text, start.line as usize).unwrap_or_default();
            let line = text[line].trim_end();
            let code = line.trim_start();
            let gone = line.len() - code.len();
            let from = byte_at(line, start.character).saturating_sub(gone);
            let to = match location.range.end.line == start.line {
                true => byte_at(line, location.range.end.character).saturating_sub(gone),
                false => code.len(),
            };
            (code.to_owned(), from..to.max(from))
        });
        let (code, mark) = shown.unwrap_or_default();
        Row {
            place,
            path: location.path.clone(),
            line: start.line,
            code,
            mark,
        }
    };
    let mut rows: Vec<Row> = places.iter().enumerate().map(row).collect();
    rows.sort_by(|a, b| {
        let key = |row: &Row| (row.path != current, row.line);
        let by_path = a.path.cmp(&b.path);
        key(a)
            .0
            .cmp(&key(b).0)
            .then(by_path)
            .then(a.line.cmp(&b.line))
    });
    rows
}

/// The byte of a UTF-16 column of a line.
fn byte_at(line: &str, column: u32) -> usize {
    let mut units = 0;
    for (at, character) in line.char_indices() {
        if units >= column {
            return at;
        }
        units += character.len_utf16() as u32;
    }
    line.len()
}

/// The numbers of the rows that are shown.
pub fn shown(
    rows: &[Row],
    scope: Scope,
    current: &str,
    open: &[String],
    typed: &str,
) -> Vec<usize> {
    let letters = typed.trim().to_lowercase();
    let is_in = |row: &Row| match scope {
        Scope::CurrentFile => row.path == current,
        Scope::OpenFiles => open.contains(&row.path),
        Scope::Project => !is_of_a_library(&row.path),
        Scope::Everything => true,
    };
    let numbered = rows.iter().enumerate();
    let shown = numbered.filter(|(_, row)| is_in(row) && row.has(&letters));
    shown.map(|(number, _)| number).collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    fn at(path: &str, line: u32, start: u32, end: u32) -> Location {
        Location {
            path: path.into(),
            range: Range::new(Position::new(line, start), Position::new(line, end)),
        }
    }

    fn texts(files: &[(&str, &str)]) -> HashMap<String, Arc<str>> {
        let files = files.iter();
        files
            .map(|(path, text)| ((*path).into(), (*text).into()))
            .collect()
    }

    /// N5: a row is the line without its indentation with the usage in it, also after signs of two UTF-16 units; a file
    /// that is not read has its row without the code.
    #[test]
    fn n5_a_row_has_the_line_and_the_usage_in_it() {
        let read = texts(&[("src/a.ts", "x\n    '👋', user;  \n")]);
        let places = [at("src/a.ts", 1, 10, 14), at("src/b.ts", 6, 0, 4)];
        let rows = rows(&places, &read, "");
        assert_eq!(rows[0].code, "'👋', user;");
        assert_eq!(&rows[0].code[rows[0].mark.clone()], "user");
        assert_eq!((rows[0].name(), rows[0].line), ("a.ts", 1));
        assert_eq!((rows[1].code.as_str(), rows[1].line), ("", 6));
    }

    /// N5: the file the person is in comes first, the others by their paths.
    #[test]
    fn n5_the_current_file_is_first() {
        let places = [
            at("a.ts", 9, 0, 1),
            at("c.ts", 5, 0, 1),
            at("b.ts", 0, 0, 1),
            at("c.ts", 2, 0, 1),
        ];
        let rows = rows(&places, &HashMap::new(), "c.ts");
        let order: Vec<_> = rows
            .iter()
            .map(|row| (row.path.as_str(), row.line))
            .collect();
        assert_eq!(order, [("c.ts", 2), ("c.ts", 5), ("a.ts", 9), ("b.ts", 0)]);
        assert_eq!(rows[0].place, 3, "the number in what was found");
    }

    /// N5: a scope leaves out the files that are not in it, and the letters the rows without them.
    #[test]
    fn n5_the_scope_and_the_letters_choose_the_rows() {
        let files = [
            "src/a.ts",
            "src/b.ts",
            "node_modules/x/i.ts",
            "/usr/lib/dom.d.ts",
        ];
        let places = files.map(|path| at(path, 0, 0, 1));
        let read = texts(&[("src/a.ts", "Greeting"), ("src/b.ts", "name")]);
        let rows = rows(&places, &read, "src/a.ts");
        let shown = |scope, typed: &str| -> Vec<String> {
            let open = ["src/a.ts".to_owned(), "node_modules/x/i.ts".to_owned()];
            let shown = shown(&rows, scope, "src/a.ts", &open, typed);
            shown.into_iter().map(|at| rows[at].path.clone()).collect()
        };
        assert_eq!(shown(Scope::CurrentFile, ""), ["src/a.ts"]);
        assert_eq!(
            shown(Scope::OpenFiles, ""),
            ["src/a.ts", "node_modules/x/i.ts"]
        );
        assert_eq!(shown(Scope::Project, ""), ["src/a.ts", "src/b.ts"]);
        assert_eq!(shown(Scope::Everything, "").len(), 4);
        assert_eq!(shown(Scope::Project, "greet"), ["src/a.ts"], "the code");
        assert_eq!(shown(Scope::Project, "B.TS"), ["src/b.ts"], "the file");
        assert!(shown(Scope::Project, "dom").is_empty());
        assert_eq!(Scope::CurrentFile.wider().wider(), Scope::Everything);
    }
}
