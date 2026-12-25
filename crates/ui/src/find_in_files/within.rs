//! Where Find in Files looks and what of a text counts (N35, docs/decisions/0182). The sources of the kind `text` know a
//! directory and masks of files only, so a search is one question to them or two ([`Plan`]), and what they cannot tell is
//! sifted out of their answer on the threads of the core ([`Filter`]): the matches that are not in the comments or in the
//! strings, the files of a set that the masks of the person do not have.

use std::{collections::VecDeque, ops::Range};

use regex::{Regex, RegexBuilder};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode,
    api::{
        errors::ApiError,
        positions::Lines,
        search::{SearchOptions, SearchResult, SearchTarget},
        text::{Position, Range as Places},
        vcs::FileState,
    },
};
use webcyclone_view_api::CodeKinds;

use super::{
    live::{Asked, place_of},
    rewrite::{Files, Read},
};
use crate::{
    editor::{
        code::{self, Part},
        data::language_of,
    },
    window::State,
};

/// What of the text of a file counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Context {
    #[default]
    Anywhere,
    InComments,
    InStrings,
    ExceptComments,
    ExceptStrings,
    ExceptBoth,
}

impl Context {
    pub const ALL: [Self; 6] = [
        Self::Anywhere,
        Self::InComments,
        Self::InStrings,
        Self::ExceptComments,
        Self::ExceptStrings,
        Self::ExceptBoth,
    ];

    pub fn title(self) -> String {
        match self {
            Self::Anywhere => t!("find_in_files.anywhere"),
            Self::InComments => t!("find_in_files.in_comments"),
            Self::InStrings => t!("find_in_files.in_strings"),
            Self::ExceptComments => t!("find_in_files.except_comments"),
            Self::ExceptStrings => t!("find_in_files.except_strings"),
            Self::ExceptBoth => t!("find_in_files.except_both"),
        }
        .into_owned()
    }

    /// As it is kept between the runs.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Anywhere => "anywhere",
            Self::InComments => "comments",
            Self::InStrings => "strings",
            Self::ExceptComments => "except-comments",
            Self::ExceptStrings => "except-strings",
            Self::ExceptBoth => "except-both",
        }
    }

    /// Whether the bytes `at` of a text with these kinds of words count. A match that is in a comment only in part is
    /// not in it.
    pub fn admits(self, kinds: &CodeKinds, at: &Range<usize>) -> bool {
        let part = |byte: usize| {
            let after = kinds.partition_point(|(word, _)| word.start <= byte);
            let (word, kind) = kinds.get(after.checked_sub(1)?)?;
            code::part_of(*kind).filter(|_| byte < word.end)
        };
        let is_in = |wanted: Part| {
            let last = at.end.saturating_sub(1).max(at.start);
            part(at.start) == Some(wanted) && part(last) == Some(wanted)
        };
        match self {
            Self::Anywhere => true,
            Self::InComments => is_in(Part::Comment),
            Self::InStrings => is_in(Part::String),
            Self::ExceptComments => !is_in(Part::Comment),
            Self::ExceptStrings => !is_in(Part::String),
            Self::ExceptBoth => !is_in(Part::Comment) && !is_in(Part::String),
        }
    }
}

/// The kinds of the words of a file, by its name.
pub(super) fn kinds_of(path: &str, text: &str) -> CodeKinds {
    code::kinds_of(&language_of(path), text)
}

/// A set of files with a name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileSet {
    /// The project and the libraries of its packages.
    #[default]
    Everything,
    Open,
    Current,
    /// The ones that git says are changed or new.
    Changed,
    Tests,
    Production,
    /// A scope of the person or of the project ([`crate::scopes`]), by its name; not in [`FileSet::ALL`].
    Named,
}

/// The files of tests, by their names and their directory, as Go to Test knows them.
const TESTS: [&str; 2] = [
    "*{.spec,.test,.e2e-spec,-spec,-test}.{ts,tsx,js,jsx,mts,cts,mjs,cjs}",
    "__tests__/",
];

/// Which files are tests: by their names and their directory, and what is in the directories that the person marked so
/// (U36, docs/decisions/0189).
#[derive(Debug)]
pub struct Tests {
    lines: Vec<String>,
    masks: Option<Masks>,
}

impl Default for Tests {
    fn default() -> Self {
        Self::with(&[])
    }
}

impl Tests {
    pub fn with(directories: &[String]) -> Self {
        let marked = directories.iter().filter_map(|directory| {
            let directory = directory.trim().trim_matches('/');
            (!directory.is_empty()).then(|| format!("/{}/", escaped(directory)))
        });
        let lines: Vec<String> = TESTS.map(str::to_owned).into_iter().chain(marked).collect();
        Self {
            masks: Masks::of(&lines),
            lines,
        }
    }

    pub fn have(&self, path: &str) -> bool {
        self.masks.as_ref().is_some_and(|masks| masks.has(path))
    }
}

/// The directory that stands for the libraries of all the packages in a question to the sources.
const LIBRARIES: &str = "node_modules";
const PACKAGE: &str = "package.json";

impl FileSet {
    pub const ALL: [Self; 6] = [
        Self::Everything,
        Self::Open,
        Self::Current,
        Self::Changed,
        Self::Tests,
        Self::Production,
    ];

    pub fn title(self) -> String {
        match self {
            Self::Everything => t!("find_in_files.everything"),
            Self::Open => t!("find_in_files.open_files"),
            Self::Current => t!("find_in_files.current_file"),
            Self::Changed => t!("find_in_files.changed_files"),
            Self::Tests => t!("find_in_files.test_files"),
            Self::Production => t!("find_in_files.production_files"),
            Self::Named => t!("find_in_files.scope"),
        }
        .into_owned()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Everything => "everything",
            Self::Open => "open",
            Self::Current => "current",
            Self::Changed => "changed",
            Self::Tests => "tests",
            Self::Production => "production",
            Self::Named => "named",
        }
    }
}

/// Which files are looked at, besides the masks and the directory of the options.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Area {
    /// All of the project, or of the directory.
    #[default]
    All,
    /// The files right in the directory, without the ones below it.
    Flat,
    /// The package of a file: of the one that was in front.
    Module(Option<String>),
    /// A set; for the current file, which one it was, for a scope its name.
    Set(FileSet, Option<String>),
}

/// What a search has besides the options that the sources know.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Within {
    pub context: Context,
    pub area: Area,
}

/// The questions to the sources that make one search.
#[derive(Debug, Default)]
pub struct Plan {
    /// One after another.
    pub(super) questions: VecDeque<SearchOptions>,
    /// The questions are about the package of this file, which is found first.
    pub(super) module_of: Option<String>,
    /// The masks that the sources are not asked with.
    masks: Option<Masks>,
    context: Context,
}

impl Plan {
    /// How to look for `asked`, by the files that are open or changed now.
    pub fn of(s: &State, asked: &Asked) -> Self {
        let options = &asked.options;
        let mut plan = Self {
            context: asked.within.context,
            ..Self::default()
        };
        match &asked.within.area {
            Area::All => plan.asks(options.clone()),
            Area::Flat => {
                let mut options = options.clone();
                let directory = options.directory.as_deref().unwrap_or_default();
                let below = match directory {
                    "" => "!/*/".to_owned(),
                    directory => format!("!/{}/*/", escaped(directory)),
                };
                options.files.push(below);
                plan.asks(options);
            }
            Area::Module(of) => {
                plan.module_of = of.clone();
                plan.asks(options.clone());
            }
            Area::Set(FileSet::Everything, _) => {
                plan.asks(options.clone());
                plan.asks(SearchOptions {
                    directory: Some(LIBRARIES.to_owned()),
                    ..options.clone()
                });
            }
            Area::Set(FileSet::Production, _) => {
                let mut options = options.clone();
                let tests = s.tool_windows.marks().tests();
                let without = tests.lines.iter().map(|mask| format!("!{mask}"));
                options.files.extend(without);
                plan.asks(options);
            }
            Area::Set(FileSet::Tests, _) => {
                let tests = s.tool_windows.marks().tests();
                plan.asks_in(options, tests.lines.clone());
            }
            Area::Set(FileSet::Named, name) => {
                let scopes = &s.editor.parts.scopes;
                let scope = name.as_ref().and_then(|name| scopes.find(name));
                // Of a scope that is no more nothing is known.
                if let Some(scope) = scope {
                    let masks = scope.masks.iter().map(|mask| mask.trim().to_owned());
                    let (without, only): (Vec<_>, Vec<_>) =
                        masks.partition(|mask| mask.starts_with('!'));
                    let mut options = options.clone();
                    options.files.extend(without);
                    match only.is_empty() {
                        true => plan.asks(options),
                        false => plan.asks_in(&options, only),
                    }
                }
            }
            Area::Set(FileSet::Current, file) => plan.asks_about(options, file.iter().cloned()),
            Area::Set(FileSet::Open, _) => {
                let open = s.editor.tabs.iter().map(|tab| tab.name.clone());
                plan.asks_about(options, open);
            }
            Area::Set(FileSet::Changed, _) => {
                let changed = changed(s).into_iter();
                let changed = changed.map(|path| format!("/{}", escaped(&path)));
                plan.asks_in(options, changed.collect());
            }
        }
        plan
    }

    fn asks(&mut self, options: SearchOptions) {
        self.questions.push_back(options);
    }

    /// The files of these masks, of them the ones that the masks of the person have.
    fn asks_in(&mut self, options: &SearchOptions, mut files: Vec<String>) {
        // Without a mask all the files would be looked at.
        if files.is_empty() {
            return;
        }
        let (without, only): (Vec<_>, Vec<_>) = options
            .files
            .iter()
            .cloned()
            .partition(|mask| mask.starts_with('!'));
        files.extend(without);
        self.masks = Masks::of(&only);
        self.asks(SearchOptions {
            files,
            ..options.clone()
        });
    }

    /// These files. The ones of a library are not in the list of the project: each is looked at in its directory. The
    /// sources do not know the ones outside of the project.
    fn asks_about(&mut self, options: &SearchOptions, files: impl Iterator<Item = String>) {
        let mut own = Vec::new();
        for file in files {
            let mask = format!("/{}", escaped(&file));
            if std::path::Path::new(&file).is_absolute() {
                continue;
            }
            match file.split('/').any(|part| part == LIBRARIES) {
                false => own.push(mask),
                true => {
                    let directory = file.rsplit_once('/').map(|(directory, _)| directory);
                    let options = SearchOptions {
                        directory: directory.map(str::to_owned),
                        ..options.clone()
                    };
                    self.asks_in(&options, vec![mask]);
                }
            }
        }
        self.asks_in(options, own);
    }

    /// What is sifted out of the answers; `None`: nothing.
    pub(super) fn filter(&mut self, files: Files) -> Option<Filter> {
        let masks = self.masks.take();
        let is_needed = masks.is_some() || self.context != Context::Anywhere;
        is_needed.then_some(Filter {
            files,
            context: self.context,
            masks,
            last: None,
            failed: None,
        })
    }
}

/// The files that git says are changed or new.
pub fn changed(s: &State) -> Vec<String> {
    let statuses = s.project.as_ref().map(|it| it.services.vcs.statuses());
    let changed = statuses.iter().flat_map(|statuses| statuses.own());
    changed
        .filter(|(_, state)| !matches!(state, FileState::Deleted | FileState::Ignored))
        .map(|(path, _)| path.to_owned())
        .collect()
}

/// The directory of the package that a file is in, by the nearest `package.json`; `None` for the project itself.
pub(super) fn module_of(files: &Files, path: &str) -> Option<String> {
    let mut directory = path;
    loop {
        (directory, _) = directory.rsplit_once('/')?;
        let package = files.paths.absolute(&format!("{directory}/{PACKAGE}"));
        if package.is_ok_and(|package| package.is_file()) {
            return Some(directory.to_owned());
        }
    }
}

/// Takes the lines that do not count out of an answer.
pub(super) struct Filter {
    files: Files,
    context: Context,
    masks: Option<Masks>,
    /// The file of the last line: the lines of a file come one after another. Without a text it cannot be read.
    last: Option<(String, Option<Words>)>,
    /// Why a file with lines could not be read: whether they count is not known, so the answer is not a whole one.
    pub(super) failed: Option<ApiError>,
}

/// A text with the kinds of its words.
struct Words {
    text: String,
    lines: Lines,
    kinds: CodeKinds,
}

impl Filter {
    pub async fn admitted(&mut self, lines: Vec<SearchResult>) -> Vec<SearchResult> {
        let mut admitted = Vec::with_capacity(lines.len());
        for line in lines {
            let Some(place) = place_of(&line) else {
                continue;
            };
            let has = |masks: &Masks| masks.has(&place.path);
            if !self.masks.as_ref().is_none_or(has) {
                continue;
            }
            if self.context == Context::Anywhere {
                admitted.push(line);
                continue;
            }
            if self
                .last
                .as_ref()
                .is_none_or(|(path, _)| *path != place.path)
            {
                let path = place.path.clone();
                let words = match self.files.read(&path).await {
                    Ok(Read { text, .. }) => Some(Words {
                        lines: Lines::new(&text),
                        kinds: kinds_of(&path, &text),
                        text,
                    }),
                    Err(error) => {
                        // A file that went away meanwhile has no lines any more.
                        if error.code != ErrorCode::DocumentsNotFound.as_str() {
                            self.failed.get_or_insert(error);
                        }
                        None
                    }
                };
                self.last = Some((path, words));
            }
            if let Some((_, Some(words))) = &self.last {
                admitted.extend(words.sifted(line, self.context));
            }
        }
        admitted
    }
}

impl Words {
    /// The line with the matches that count; its place is the first of them.
    fn sifted(&self, mut line: SearchResult, context: Context) -> Option<SearchResult> {
        let SearchTarget::Location(place) = &mut line.target else {
            return None;
        };
        let (start, first) = (place.range.start, line.matches.first().copied());
        // The label may be a part of the line: where the first match is in both says how far they are apart.
        let at = |unit: u32| {
            let from = first.map_or(0, |first| first.start);
            Position::new(start.line, start.character + unit.saturating_sub(from))
        };
        let counts = |range: Places| {
            let at = self.lines.offsets(&self.text, range);
            context.admits(&self.kinds, &at)
        };
        let Some(first) = first else {
            return counts(place.range).then_some(line);
        };
        let whole = place.range;
        line.matches.retain(|part| {
            counts(match *part == first {
                // It may go on in the next line.
                true => whole,
                false => Places::new(at(part.start), at(part.end)),
            })
        });
        let now = line.matches.first()?;
        if *now != first {
            place.range = Places::new(at(now.start), at(now.end));
        }
        Some(line)
    }
}

/// The path of a file as a mask that means only it.
pub(crate) fn escaped(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for character in path.chars() {
        if matches!(
            character,
            '\\' | '*' | '?' | '[' | ']' | '{' | '}' | '!' | '#'
        ) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Masks of files, read as the plugin `search` reads them, by the rules of `.gitignore`: one without a slash is of the name
/// of a file or of a directory anywhere, one with a slash is a path from the root; what is in a directory of a mask counts.
#[derive(Debug)]
pub(crate) struct Masks(Regex);

impl Masks {
    /// `None` without a mask that can be read.
    pub(crate) fn of(masks: &[String]) -> Option<Self> {
        let patterns: Vec<String> = masks.iter().filter_map(|mask| pattern(mask)).collect();
        if patterns.is_empty() {
            return None;
        }
        let expression = RegexBuilder::new(&format!("^(?:{})$", patterns.join("|")))
            .case_insensitive(true)
            .build();
        expression.ok().map(Self)
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        self.0.is_match(path)
    }
}

/// A mask as an expression for a whole path.
fn pattern(mask: &str) -> Option<String> {
    let mask = mask.trim();
    let (mask, is_directory) = match mask.strip_suffix('/') {
        Some(mask) => (mask, true),
        None => (mask, false),
    };
    if mask.is_empty() {
        return None;
    }
    let is_path = mask.contains('/');
    let mut pattern = match is_path {
        true => String::new(),
        false => "(?:.*/)?".to_owned(),
    };
    let mut rest = mask.strip_prefix('/').unwrap_or(mask);
    let mut braces = 0;
    while let Some(character) = rest.chars().next() {
        let mut taken = character.len_utf8();
        match character {
            '*' if rest.starts_with("**/") => {
                pattern.push_str("(?:.*/)?");
                taken = 3;
            }
            '*' if rest.starts_with("**") => {
                pattern.push_str(".*");
                taken = 2;
            }
            '*' => pattern.push_str("[^/]*"),
            '?' => pattern.push_str("[^/]"),
            '{' => {
                braces += 1;
                pattern.push_str("(?:");
            }
            '}' if braces > 0 => {
                braces -= 1;
                pattern.push(')');
            }
            ',' if braces > 0 => pattern.push('|'),
            '[' if rest[1..].contains(']') => {
                let end = rest[1..].find(']').map_or(0, |end| end + 1);
                let set = &rest[1..end];
                let (not, set) = match set.strip_prefix(['!', '^']) {
                    Some(set) => ("^", set),
                    None => ("", set),
                };
                let set = set.replace('\\', r"\\").replace('[', r"\[");
                pattern.push_str(&format!("[{not}{set}]"));
                taken = end + 1;
            }
            '\\' => {
                let next = rest[1..].chars().next()?;
                pattern.push_str(&regex::escape(next.encode_utf8(&mut [0; 4])));
                taken += next.len_utf8();
            }
            character => pattern.push_str(&regex::escape(character.encode_utf8(&mut [0; 4]))),
        }
        rest = &rest[taken..];
    }
    if braces > 0 {
        return None;
    }
    pattern.push_str(match is_directory {
        true => "/.*",
        false => "(?:/.*)?",
    });
    // One that cannot be read spoils no other.
    Regex::new(&pattern).ok().map(|_| pattern)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{languages::Location, text::Span};

    use super::*;

    const CODE: &str = "// user one\nconst user = 'user'; // user\n/* a\n user */ user();\n";

    /// The matches of `user` in the code that count.
    fn found(context: Context) -> Vec<usize> {
        let kinds = kinds_of("a.ts", CODE);
        let all = CODE.match_indices("user").map(|(at, _)| at..at + 4);
        let numbered = all.enumerate();
        let admitted = numbered.filter(|(_, at)| context.admits(&kinds, at));
        admitted.map(|(number, _)| number).collect()
    }

    /// N35: the comments, the strings and the rest of the code; a text without colors is neither.
    #[test]
    fn n35_the_context_of_a_match() {
        assert_eq!(found(Context::Anywhere), [0, 1, 2, 3, 4, 5]);
        assert_eq!(found(Context::InComments), [0, 3, 4]);
        assert_eq!(found(Context::InStrings), [2]);
        assert_eq!(found(Context::ExceptComments), [1, 2, 5]);
        assert_eq!(found(Context::ExceptStrings), [0, 1, 3, 4, 5]);
        assert_eq!(found(Context::ExceptBoth), [1, 5]);

        let kinds = kinds_of("notes.txt", CODE);
        assert!(!Context::InComments.admits(&kinds, &(3..7)));
        assert!(Context::ExceptBoth.admits(&kinds, &(3..7)));
        // `one` and the line after it: the match is in the comment only in part.
        let kinds = kinds_of("a.ts", CODE);
        assert!(!Context::InComments.admits(&kinds, &(8..17)));
    }

    /// N35: of a line the matches stay that count, and its place is the first of them, also when the line is shown in
    /// part.
    #[test]
    fn n35_a_line_keeps_the_matches_that_count() {
        let words = Words {
            text: CODE.to_owned(),
            lines: Lines::new(CODE),
            kinds: kinds_of("a.ts", CODE),
        };
        // `const user = 'user'; // user` from its fourth character on, after the sign of the cut.
        let line = SearchResult {
            label: "…st user = 'user'; // user".into(),
            matches: [4, 12, 22]
                .map(|start| Span {
                    start,
                    end: start + 4,
                })
                .into(),
            detail: None,
            icon: None,
            rank: 0,
            target: SearchTarget::Location(Location {
                path: "a.ts".into(),
                range: Places::new(Position::new(1, 6), Position::new(1, 10)),
            }),
        };
        let place = |context| {
            let line = words.sifted(line.clone(), context)?;
            let place = place_of(&line)?.range;
            let starts: Vec<u32> = line.matches.iter().map(|part| part.start).collect();
            Some((place.start.character, place.end.character, starts))
        };
        assert_eq!(place(Context::Anywhere), Some((6, 10, vec![4, 12, 22])));
        assert_eq!(place(Context::InStrings), Some((14, 18, vec![12])));
        assert_eq!(place(Context::InComments), Some((24, 28, vec![22])));
        assert_eq!(place(Context::ExceptStrings), Some((6, 10, vec![4, 22])));
        let mut other = line.clone();
        other.matches.truncate(1);
        assert_eq!(words.sifted(other, Context::InComments), None);
    }

    /// N35, N10: the masks of the person mean here what they mean in the plugin.
    #[test]
    fn n35_the_masks_are_the_ones_of_the_search() {
        let has = |mask: &str, path: &str| {
            Masks::of(&[mask.to_owned()]).is_some_and(|masks| masks.has(path))
        };
        for (mask, path, wanted) in [
            ("*.ts", "src/a.ts", true),
            ("*.TS", "a.ts", true),
            ("*.ts", "a.tsx", false),
            ("a.ts", "src/a.ts", true),
            ("a.ts", "src/ba.ts", false),
            ("src", "src/deep/a.ts", true),
            ("src/", "lib/src/a.ts", true),
            ("src/", "lib/src", false),
            ("/src/*.ts", "src/a.ts", true),
            ("/src/*.ts", "src/deep/a.ts", false),
            ("src/**/a.ts", "src/a.ts", true),
            ("src/**/a.ts", "src/x/y/a.ts", true),
            ("src/**", "src/x/y/a.ts", true),
            ("*.{ts,js}", "a.js", true),
            ("[ab].ts", "b.ts", true),
            ("[!ab].ts", "b.ts", false),
            ("?.ts", "ab.ts", false),
            (r"\[id\].ts", "[id].ts", true),
            ("a+b.ts", "a+b.ts", true),
        ] {
            assert_eq!(has(mask, path), wanted, "{mask} {path}");
        }
        assert!(Masks::of(&["{a".into(), " ".into()]).is_none());
        let path = "src/[id]/{a}!#*.ts";
        assert!(has(&format!("/{}", escaped(path)), path));
        assert!(!has(&format!("/{}", escaped(path)), "src/i/a!#x.ts"));
    }
}
