//! What Replace in Files does with the texts (N11), on the threads of the core. The matches are found anew in the text a
//! file has at that moment, with the rules of the search, and all the files change together or none does
//! (`documents.apply`): the open ones in their tabs, where Undo takes the whole change back, the others on the disk.
//!
//! What was changed can be taken back without a tab too ([`take_back`]): a file goes back while it has the text that the
//! change left.

use std::{ops::Range, sync::Arc};

use webcyclone_core::{
    ProjectPaths,
    api::{
        documents::{DocumentEdits, Documents as _},
        errors::ApiError,
        languages::Location,
        positions::Lines,
        text::TextEdit,
    },
    documents::{DocumentService, disk},
};

use super::{
    live::Asked,
    within::{Context, kinds_of},
};
use crate::{
    editor::{
        find::{
            query::{Matcher, Query},
            template::Template,
        },
        kinds::lock,
    },
    project::Project,
};

/// Edits of a text: ranges of its bytes, in order and apart, and what is put there.
type Edits = Vec<(Range<usize>, String)>;

/// What takes the place of the matches.
#[derive(Clone, Debug)]
pub struct Rewrite {
    matcher: Matcher,
    new: Template,
    keeps_case: bool,
    /// What of a text counts (N35).
    context: Context,
}

impl Rewrite {
    /// `None` when nothing is looked for, and when the pattern or the replacement cannot be read.
    pub fn new(asked: &Asked, new: &str, keeps_case: bool) -> Option<Self> {
        let Asked {
            query,
            options,
            within,
        } = asked;
        // An expression in any case, as the search has it: they agree on which letters are the same.
        let text = match options.regular_expression {
            true => query.to_owned(),
            false => regex::escape(query),
        };
        // A line of what is typed ends as the lines of the file do.
        let text = text.replace('\n', r"\r?\n");
        let query = Query {
            text,
            match_case: options.match_case,
            whole_words: options.whole_word,
            is_regex: true,
        };
        let matcher = query.matcher().ok()??;
        let new = match options.regular_expression {
            true => matcher.read(new).ok()?,
            false => Template::of(new),
        };
        Some(Self {
            matcher,
            new,
            keeps_case,
            context: within.context,
        })
    }

    /// The matches of the text of a file and what takes their place: all of them, or the ones that begin in the line of
    /// `place`, when the first of them is still there.
    fn edits(&self, path: &str, text: &str, place: Option<&Location>) -> Edits {
        let kinds = match self.context {
            Context::Anywhere => Vec::new(),
            _ => kinds_of(path, text),
        };
        let found = self.matcher.find_in(text, 0..text.len());
        // The search does not show the matches between two characters.
        let found = found.filter(|range| !range.is_empty() && self.context.admits(&kinds, range));
        let ranges: Vec<_> = match place {
            None => found.collect(),
            Some(place) => {
                let lines = Lines::new(text);
                let first = lines.offset(text, place.range.start);
                let line = lines.line(text, place.range.start.line as usize);
                let end = line.map_or(text.len(), |line| line.end);
                let after = found.skip_while(|range| range.start < first);
                let mut there = after.take_while(|range| range.start <= end).peekable();
                match there.peek().is_some_and(|range| range.start == first) {
                    true => there.collect(),
                    false => Vec::new(),
                }
            }
        };
        let with = |range: Range<usize>| {
            let new = &self.new;
            let new = self
                .matcher
                .replacement(text, &[], &range, new, self.keeps_case);
            (range, new)
        };
        ranges.into_iter().map(with).collect()
    }
}

/// Where to replace.
#[derive(Clone, Debug)]
pub enum Places {
    /// Every match in the files.
    Files(Vec<String>),
    /// The matches of one line, by the place of the first one.
    Line(Location),
}

/// A change that was made, as it can be taken back.
#[derive(Debug, Default)]
pub struct Made {
    pub files: Vec<Back>,
    pub matches: usize,
    /// The files with the read-only attribute: they were left alone.
    pub read_only: Vec<String>,
}

/// How a file goes back: by the edits of the text the change left. The texts themselves are not kept, there may be
/// thousands.
#[derive(Debug)]
pub struct Back {
    path: String,
    /// The hashes of the text before the change and after it.
    was: u64,
    is: u64,
    edits: Vec<TextEdit>,
}

impl Made {
    /// How many lines the change of one line added after it.
    pub fn added_lines(&self) -> i64 {
        let edits = self.files.iter().flat_map(|file| &file.edits);
        let added = edits.map(|edit| {
            let now = i64::from(edit.range.end.line - edit.range.start.line);
            now - edit.new_text.matches('\n').count() as i64
        });
        added.sum()
    }
}

/// The files of a project, open or not.
#[derive(Clone)]
pub struct Files {
    pub documents: DocumentService,
    pub paths: Arc<ProjectPaths>,
}

/// The text of a file, with its version when it is open.
pub struct Read {
    pub text: String,
    pub version: Option<u32>,
}

impl Files {
    pub fn of(project: &Project) -> Self {
        Self {
            documents: project.documents.clone(),
            paths: project.paths.clone(),
        }
    }

    pub async fn read(&self, path: &str) -> Result<Read, ApiError> {
        if let Some(open) = self.documents.text(path.to_owned()) {
            return Ok(Read {
                text: open.text,
                version: Some(open.version),
            });
        }
        let text = self.documents.read(path.to_owned()).await?;
        Ok(Read {
            text,
            version: None,
        })
    }

    fn is_read_only(&self, path: &str) -> bool {
        let file = self.paths.absolute(path);
        file.is_ok_and(|file| lock::is_read_only(&file).unwrap_or(false))
    }
}

/// Replaces the matches there; an empty change when there are none any more.
pub async fn make(files: Files, rewrite: Rewrite, places: Places) -> Result<Made, ApiError> {
    let (paths, place) = match places {
        Places::Files(paths) => (paths, None),
        Places::Line(place) => (vec![place.path.clone()], Some(place)),
    };
    let mut made = Made::default();
    let mut all = Vec::with_capacity(paths.len());
    for path in paths {
        if files.is_read_only(&path) {
            made.read_only.push(path);
            continue;
        }
        let Read { text, version } = files.read(&path).await?;
        let edits = rewrite.edits(&path, &text, place.as_ref());
        // Another task may have to go on: there may be thousands of files.
        futures_lite::future::yield_now().await;
        if edits.is_empty() {
            continue;
        }
        made.matches += edits.len();
        let (after, back) = rewritten(&text, &edits);
        made.files.push(Back {
            path: path.clone(),
            was: disk::hash(text.as_bytes()),
            is: disk::hash(after.as_bytes()),
            edits: at_positions(&after, back),
        });
        all.push(DocumentEdits {
            path,
            version,
            edits: at_positions(&text, edits),
        });
    }
    if !all.is_empty() {
        files.documents.apply(all).await?;
    }
    Ok(made)
}

/// Takes a change back in the files that have the text it left, and gives the names of the ones that keep it. One that
/// went back already, by Undo in a tab, is as it should be.
pub async fn take_back(files: Files, made: Arc<Vec<Back>>) -> Result<Vec<String>, ApiError> {
    let mut left = Vec::new();
    let mut all = Vec::with_capacity(made.len());
    for back in made.iter() {
        let Ok(Read { text, version }) = files.read(&back.path).await else {
            left.push(back.path.clone());
            continue;
        };
        let is = disk::hash(text.as_bytes());
        if is == back.is {
            all.push(DocumentEdits {
                path: back.path.clone(),
                version,
                edits: back.edits.clone(),
            });
        } else if is != back.was {
            left.push(back.path.clone());
        }
        futures_lite::future::yield_now().await;
    }
    if !all.is_empty() {
        files.documents.apply(all).await?;
    }
    Ok(left)
}

/// The text after the edits, and the edits of it that make the text before.
fn rewritten(text: &str, edits: &Edits) -> (String, Edits) {
    let mut after = String::with_capacity(text.len());
    let mut back = Vec::with_capacity(edits.len());
    let mut copied = 0;
    for (range, new) in edits {
        after.push_str(&text[copied..range.start]);
        let start = after.len();
        after.push_str(new);
        back.push((start..after.len(), text[range.clone()].to_owned()));
        copied = range.end;
    }
    after.push_str(&text[copied..]);
    (after, back)
}

fn at_positions(text: &str, edits: Edits) -> Vec<TextEdit> {
    let lines = Lines::new(text);
    let edits = edits.into_iter();
    edits
        .map(|(range, new)| TextEdit::new(lines.range(text, range), new))
        .collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range as Places};

    use webcyclone_core::api::search::SearchOptions;

    use super::*;

    fn rewrite(query: &str, new: &str, change: impl FnOnce(&mut SearchOptions)) -> Option<Rewrite> {
        let mut options = SearchOptions {
            directory: None,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            files: Vec::new(),
        };
        change(&mut options);
        Rewrite::new(&Asked::of(query.to_owned(), options), new, false)
    }

    fn replaced(text: &str, rewrite: &Rewrite) -> String {
        rewritten(text, &rewrite.edits("a.ts", text, None)).0
    }

    fn at(line: u32, character: u32) -> Location {
        let at = Position::new(line, character);
        Location {
            path: "a.ts".into(),
            range: Places::new(at, at),
        }
    }

    /// N11: the matches of the search are what is replaced, with its switches; a text that is no expression is put as it
    /// is, whatever signs it has.
    #[test]
    fn n11_the_switches_are_the_ones_of_the_search() {
        let any = rewrite("user", "$1\\u", |_| {}).unwrap();
        assert_eq!(replaced("User users", &any), "$1\\u $1\\us");
        let exact = rewrite("user", "x", |options| options.match_case = true).unwrap();
        assert_eq!(replaced("User users", &exact), "User xs");
        let words = rewrite("user", "x", |options| options.whole_word = true).unwrap();
        assert_eq!(replaced("User users $user", &words), "x users $user");
        // A sign is no part of a word: what is before it does not matter.
        let member = rewrite(".name", "()", |options| options.whole_word = true).unwrap();
        assert_eq!(replaced("a.name a.names", &member), "a() a.names");
        assert!(rewrite("", "x", |_| {}).is_none());
    }

    /// N11: the groups of an expression go into the replacement, in another case too; what cannot be read replaces
    /// nothing. A match between two characters is none, as in the list.
    #[test]
    fn n11_the_groups_of_an_expression() {
        let regex = |options: &mut SearchOptions| options.regular_expression = true;
        let turned = rewrite(r"(\w+)-(\w+)", r"$2\u$1", regex).unwrap();
        assert_eq!(replaced("ab-cd\nef-gh", &turned), "cdAb\nghEf");
        assert!(rewrite("(a)", "$2", regex).is_none());
        assert!(rewrite("(a", "b", regex).is_none());
        let empty = rewrite("x*", "-", regex).unwrap();
        assert_eq!(replaced("axxb", &empty), "a-b");
        let lines = rewrite("^a$", "b", regex).unwrap();
        assert_eq!(replaced("a\naa\na", &lines), "b\naa\nb");
    }

    /// N11: Replace changes the matches of one line, all of them, and nothing when the first one is not there any more.
    #[test]
    fn n11_one_line_is_replaced_while_it_is_there() {
        let user = rewrite("user", "client", |_| {}).unwrap();
        let text = "user;\n  user = user;\nuser;";
        let edits = user.edits("a.ts", text, Some(&at(1, 2)));
        assert_eq!(
            rewritten(text, &edits).0,
            "user;\n  client = client;\nuser;"
        );
        assert!(user.edits("a.ts", text, Some(&at(1, 1))).is_empty());
        assert!(user.edits("a.ts", text, Some(&at(7, 0))).is_empty());
    }

    /// N11: the edits that take a change back are of the text it left, with its lines.
    #[test]
    fn n11_the_way_back() {
        let text = "a, b\nа, 👋 b";
        let broken = rewrite(", ", ",\n", |_| {}).unwrap();
        let (after, back) = rewritten(text, &broken.edits("a.ts", text, None));
        assert_eq!(after, "a,\nb\nа,\n👋 b");
        assert_eq!(rewritten(&after, &back).0, text);
        let edits = at_positions(&after, back);
        let first = Places::new(Position::new(0, 1), Position::new(1, 0));
        assert_eq!((edits[0].range, edits[0].new_text.as_str()), (first, ", "));
        let made = Made {
            files: vec![Back {
                path: String::new(),
                was: 0,
                is: 1,
                edits,
            }],
            ..Made::default()
        };
        assert_eq!(made.added_lines(), 2);
    }

    /// N35: what does not count stays as it is; a query of several lines is replaced whatever its lines end with.
    #[test]
    fn n35_only_what_counts_is_replaced() {
        let mut asked = Asked::of("user".into(), {
            SearchOptions {
                directory: None,
                match_case: false,
                whole_word: false,
                regular_expression: false,
                files: Vec::new(),
            }
        });
        asked.within.context = Context::InComments;
        let in_comments = Rewrite::new(&asked, "client", false).unwrap();
        let text = "user(); // user, user\n";
        assert_eq!(replaced(text, &in_comments), "user(); // client, client\n");
        let edits = in_comments.edits("a.ts", text, Some(&at(0, 11)));
        assert_eq!(edits.len(), 2);

        let lines = rewrite("a\nb", "c", |_| {}).unwrap();
        assert_eq!(replaced("a\r\nb a\nb ab", &lines), "c c ab");
    }
}
