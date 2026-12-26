//! What an agent changes in the code once the person agreed (L13, LG-146, docs/decisions/0212, section 10): a name in the
//! whole project, and the look of files. The changes are found first and are nobody's yet; [`Changes::make`] does them in
//! one step of undo, and only while every text is the one they were found for.
//!
//! Who asks the person is `webcyclone_app::control`: nothing here asks, and nothing here is a command, so an agent does not
//! reach it with `commands.execute`.

use std::sync::Arc;

use webcyclone_core::{
    ErrorCode, ForAgent, Runtime,
    api::{
        documents::{Document as Record, Documents as _},
        errors::ApiError,
        languages::Feature,
        text::Position,
    },
    documents::{DocumentService, DocumentStore},
};

use super::{
    bulk::{self, Hidden, Work},
    prettier::may_format,
    tidy::{self, Parts, Step},
};
use crate::{
    agent_questions::Difference,
    editor::{
        Editor,
        kinds::{protection::is_protected, types::language_of},
        language::tools,
        refactor::{
            moving::Services,
            plan::{self, Change, Plan},
            preview::Pending,
            symbol::{Besides, Rename},
        },
    },
    project::Project,
};

/// So many lines stand around a change when it is shown.
const AROUND: usize = 2;
/// A longer difference is not shown: the list of the files says it.
const LONGEST: usize = 1024 * 1024;

/// What the changes are found and made with.
#[derive(Clone)]
pub struct Changes {
    tools: tools::Services,
    services: Services,
    store: DocumentStore,
    runtime: Arc<dyn Runtime>,
}

/// How a file is formatted.
enum Way {
    /// It has a tab.
    Open(Record),
    Closed(Box<Work>),
    /// Nobody does it, and why.
    Not(String),
}

/// The files to format, as the main thread knows them.
pub struct Files(Vec<(String, Way)>);

/// A file that stays as it is, and why.
pub type Failed = (String, String);

impl Files {
    /// The ones that somebody formats, and the others.
    pub fn apart(self) -> (Vec<String>, Vec<Failed>) {
        let (mut can, mut failed) = (Vec::new(), Vec::new());
        for (path, way) in self.0 {
            match way {
                Way::Not(why) => failed.push((path, why)),
                Way::Open(_) | Way::Closed(_) => can.push(path),
            }
        }
        (can, failed)
    }
}

/// What was changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// The files with how many places of each.
    pub files: Vec<(String, usize)>,
    /// The open ones that had changes of the person already: they are not saved.
    pub unsaved: Vec<String>,
}

impl Changes {
    /// On the main thread. `None`: the services of the language are not there yet.
    pub fn of(project: &Project, editor: &Editor) -> Option<Self> {
        let tools = tools::services(editor)?;
        let services = Services {
            search: project.services.search.clone(),
            documents: project.documents.clone(),
            paths: project.paths.clone(),
        };
        Some(Self {
            tools,
            services,
            store: project.documents.store().clone(),
            runtime: project.runtime.clone(),
        })
    }

    fn documents(&self) -> &DocumentService {
        &self.services.documents
    }

    /// All that a new name changes in the code; the file keeps its own. A file without a tab is one for the servers
    /// meanwhile.
    pub async fn renaming(
        &self,
        record: Record,
        position: Position,
        new: String,
    ) -> Result<Pending, ApiError> {
        let path = record.path.clone();
        let _hidden = match self.store.get(&path) {
            Some(_) => None,
            None => {
                let text = self.documents().read(path.clone()).await?;
                let calls = self.tools.calls.clone();
                let mut hidden = Hidden::new(self.store.clone(), calls, record);
                hidden.put(&text.into());
                Some(hidden)
            }
        };
        let rename = Rename {
            path,
            position,
            new,
            besides: Besides {
                leaves_the_file: true,
                ..Besides::default()
            },
            previews: false,
        };
        self.services.renaming(&self.tools.calls, &rename).await
    }

    /// Which of the files can be formatted, on the main thread.
    pub fn files(&self, editor: &Editor, paths: Vec<String>) -> Files {
        let ways = paths.into_iter().map(|path| {
            let way = self.way(editor, &path);
            (path, way)
        });
        Files(ways.collect())
    }

    fn way(&self, editor: &Editor, path: &str) -> Way {
        let language = language_of(editor, path);
        let formats = self.tools.calls.has_feature(&language, Feature::Formatting);
        if !formats || !may_format(&language, path) {
            return Way::Not(format!("nobody formats {language} in this project"));
        }
        if is_protected(editor, path) {
            return Way::Not("the file is protected from changes".into());
        }
        match self.store.get(path) {
            Some(open) => Way::Open(open.document),
            None => match bulk::work(editor, path, vec![Step::Format(Parts::Whole)]) {
                Some(work) => Way::Closed(Box::new(work)),
                None => Way::Not("the editor is not ready".into()),
            },
        }
    }

    /// What the formatters of the project change in the files.
    pub async fn formatting(&self, files: Files) -> (Plan, Vec<Failed>) {
        let (mut plan, mut failed) = (Plan::default(), Vec::new());
        for (path, way) in files.0 {
            match self.formatted(&path, way).await {
                Ok((text, changes)) => plan.add(path, text, changes),
                Err(why) => failed.push((path, why)),
            }
        }
        (plan, failed)
    }

    async fn formatted(&self, path: &str, way: Way) -> Result<(Arc<str>, Vec<Change>), String> {
        let changed = || "the file changed while it was formatted".to_owned();
        let edits = match way {
            Way::Not(why) => return Err(why),
            Way::Open(record) => {
                let step = Step::Format(Parts::Whole);
                let asked = tidy::formatted(&self.tools.calls, &record, &step, None);
                let answer = match asked {
                    Ok(edits) => edits.await,
                    Err(error) => Err(error),
                };
                let edits = answer.map_err(|error| error.message)?;
                let version = self.store.get(path).map(|open| open.document.version);
                if version != Some(record.version) {
                    return Err(changed());
                }
                edits.unwrap_or_default()
            }
            Way::Closed(work) => {
                let ready = work.done(path).await?;
                let now = self.documents().read(path.to_owned()).await;
                let now = now.map_err(|error| error.message)?;
                match ready {
                    Some(ready) if !ready.is_for(&now) => return Err(changed()),
                    Some(ready) => ready.edits,
                    None => Vec::new(),
                }
            }
        };
        let text = self.documents().read(path.to_owned()).await;
        let text: Arc<str> = text.map_err(|error| error.message)?.into();
        let changes = tidy::in_bytes(&text, &edits).into_iter();
        let changes = changes.map(|(range, new)| Change::code(range, new));
        Ok((text, changes.collect()))
    }

    /// Makes the changes in all of the files or in none, and saves the open ones that had nothing unsaved. It goes on to the
    /// end, as the agent's, also when nobody waits for it any more.
    pub async fn make(&self, plan: Plan) -> Result<Made, ApiError> {
        let changes = self.clone();
        let (told, heard) = async_channel::bounded(1);
        let work = async move {
            let _ = told.send(changes.made(plan).await).await;
        };
        self.runtime.spawn(Box::pin(ForAgent::new(work)));
        heard.recv().await.unwrap_or_else(|_| {
            Err(ErrorCode::ControlInternal.error(
                "the changes of an agent",
                "the work ended without an answer",
                "an answer",
                "look at the files, then call again",
            ))
        })
    }

    async fn made(self, plan: Plan) -> Result<Made, ApiError> {
        let mut made = Made::default();
        let mut to_save = Vec::new();
        for document in &plan.documents {
            made.files
                .push((document.name.clone(), document.changes.len()));
            match self.store.get(&document.name) {
                Some(open) if open.is_modified => made.unsaved.push(document.name.clone()),
                Some(_) => to_save.push(document.name.clone()),
                None => {}
            }
        }
        let services = &self.services;
        let file_of = |name: &str| services.file_of(name);
        plan::apply(self.documents(), file_of, &plan, str::to_owned).await?;
        if !to_save.is_empty() {
            self.documents().save(to_save).await?;
        }
        Ok(made)
    }
}

/// The places that change with a few lines around, before and after: what the person looks at. `None`: it is too long.
pub fn difference(plan: &Plan, documents: &DocumentService) -> Option<Difference> {
    let (mut old, mut new) = (String::new(), String::new());
    for document in &plan.documents {
        for (line, before, after) in parts(&document.text, &document.changes) {
            let head = format!("── {}:{line}\n", document.name);
            for (all, part) in [(&mut old, before), (&mut new, after)] {
                all.push_str(&head);
                all.push_str(&part);
                all.push('\n');
            }
            if old.len().max(new.len()) > LONGEST {
                return None;
            }
        }
    }
    let first = plan.documents.first()?;
    Some(Difference {
        old,
        new,
        language: documents.language_of(first.name.clone()),
    })
}

/// The parts of a text with changes: the number of the first line, from one, the lines before and the lines after.
fn parts(text: &str, changes: &[Change]) -> Vec<(usize, String, String)> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let line_of = |at: usize| starts.partition_point(|start| *start <= at) - 1;
    let last = starts.len() - 1;
    let mut groups: Vec<(usize, usize, Vec<&Change>)> = Vec::new();
    for change in changes {
        let first = line_of(change.range.start).saturating_sub(AROUND);
        let end = (line_of(change.range.end) + AROUND).min(last);
        match groups.last_mut() {
            Some((_, known, of_it)) if first <= *known + 1 => {
                *known = end.max(*known);
                of_it.push(change);
            }
            _ => groups.push((first, end, vec![change])),
        }
    }
    let part = |(first, end, changes): (usize, usize, Vec<&Change>)| {
        let from = starts[first];
        let to = starts.get(end + 1).map_or(text.len(), |next| next - 1);
        let (mut after, mut at) = (String::new(), from);
        for change in changes {
            after.push_str(&text[at..change.range.start]);
            after.push_str(&change.new);
            at = change.range.end;
        }
        after.push_str(text.get(at..to).unwrap_or_default());
        (first + 1, text[from..to].to_owned(), after)
    };
    groups.into_iter().map(part).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L13: the person sees the changed lines with the ones around, near changes together and far ones apart.
    #[test]
    fn l13_what_changes_is_shown_with_its_lines() {
        let text = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj";
        let at = |letter: char| text.find(letter).unwrap();
        let change = |letter: char, new: &str| Change::code(at(letter)..at(letter) + 1, new);
        let found = parts(
            text,
            &[change('a', "A"), change('c', "C1\nC2"), change('j', "")],
        );
        let expected = [
            (1, "a\nb\nc\nd\ne", "A\nb\nC1\nC2\nd\ne"),
            (8, "h\ni\nj", "h\ni\n"),
        ];
        let expected = expected.map(|(line, old, new)| (line, old.to_owned(), new.to_owned()));
        assert_eq!(found, expected);
        // A change that takes the end of its line away.
        let joined = parts("a\nb\nc\nd\ne", &[Change::code(1..2, " ")]);
        assert_eq!(
            joined,
            [(1, "a\nb\nc\nd".to_owned(), "a b\nc\nd".to_owned())]
        );
    }
}
