//! Rename of what the code declares (N46, NV-139, NV-140, NV-141, docs/decisions/0187). The server gives the edits of the
//! code; what it does not do is done here: the words in comments, strings and other files, the members it knows no type
//! of, the file that has the name of its class, and what the new name meets in the texts.

use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
    sync::Arc,
};

use webcyclone_core::{
    Answer, Calls, ProjectPaths,
    api::{
        commands::{Argument, Parameter},
        documents::{DocumentEdits, Documents as _},
        errors::ApiError,
        languages::{RenameAnswer, RenameCheck},
        positions::Lines,
        text::Position,
        values::{Value, ValueKind},
    },
    documents::DocumentService,
};

use super::{
    asked::{MENTIONS, PREVIEW, said},
    code::{Code, as_a_variable, name_of},
    conflicts::{Conflict, clashes},
    file_names::follows,
    mentions::is_a_comment_or_a_string,
    moving::{Services, Wanted},
    paths::{Move, directory, last},
    plan::{Change, Group, Plan, stale},
    preview::Pending,
    specifiers::reads_as,
};
use crate::editor::{
    files::TO,
    plugin::PATH,
    structure::Structure,
    syntax::{Id, Kind, Role},
};

/// Renames the symbol at a place of an open document: `path`, `line`, `character`, `to` and what is wanted besides.
/// The dialog of Rename runs it.
pub const RENAME_SYMBOL: &str = "editor.rename-symbol";
/// "Search for text occurrences": the words of files that are no scripts.
pub const TEXTS: &str = "text-occurrences";
/// "Search for dynamic references": the members with the name whose type the server does not know.
pub const DYNAMIC: &str = "dynamic-references";
/// The file that has the name of the symbol keeps it.
pub const LEAVES_THE_FILE: &str = "leave-the-file";
pub(super) const LINE: &str = "line";
pub(super) const CHARACTER: &str = "character";

/// What is renamed besides the code that the server knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Besides {
    pub mentions: bool,
    pub texts: bool,
    pub dynamic: bool,
    pub leaves_the_file: bool,
}

/// A new name for the symbol at a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rename {
    pub path: String,
    pub position: Position,
    pub new: String,
    pub besides: Besides,
    /// What is changed is shown first.
    pub previews: bool,
}

/// The parameters of [`RENAME_SYMBOL`].
pub fn parameters() -> Vec<Parameter> {
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let texts = [PATH, TO].map(|name| parameter(name, ValueKind::Text, true));
    let numbers = [LINE, CHARACTER].map(|name| parameter(name, ValueKind::Integer, true));
    let choices = [MENTIONS, TEXTS, DYNAMIC, LEAVES_THE_FILE, PREVIEW];
    let choices = choices.map(|name| parameter(name, ValueKind::Boolean, false));
    texts.into_iter().chain(numbers).chain(choices).collect()
}

impl Rename {
    /// By the arguments of the command.
    pub fn of(args: &[Argument]) -> Self {
        let value = |name: &str| {
            let mut args = args.iter();
            args.find(|argument| argument.name == name)
                .map(|argument| &argument.value)
        };
        let text = |name: &str| match value(name) {
            Some(Value::Text(text)) => text.clone(),
            _ => String::new(),
        };
        let number = |name: &str| match value(name) {
            Some(Value::Integer(number)) => u32::try_from(*number).unwrap_or_default(),
            _ => 0,
        };
        let is_on = |name: &str| said(args, name).unwrap_or_default();
        Self {
            path: text(PATH),
            position: Position::new(number(LINE), number(CHARACTER)),
            new: text(TO),
            besides: Besides {
                mentions: is_on(MENTIONS),
                texts: is_on(TEXTS),
                dynamic: is_on(DYNAMIC),
                leaves_the_file: is_on(LEAVES_THE_FILE),
            },
            previews: is_on(PREVIEW),
        }
    }

    pub fn arguments(&self) -> Vec<Argument> {
        let is_on = |name: &str, value| Argument::new(name, Value::Boolean(value));
        let number = |name: &str, value: u32| Argument::new(name, Value::Integer(value.into()));
        vec![
            Argument::new(PATH, self.path.as_str()),
            Argument::new(TO, self.new.as_str()),
            number(LINE, self.position.line),
            number(CHARACTER, self.position.character),
            is_on(MENTIONS, self.besides.mentions),
            is_on(TEXTS, self.besides.texts),
            is_on(DYNAMIC, self.besides.dynamic),
            is_on(LEAVES_THE_FILE, self.besides.leaves_the_file),
            is_on(PREVIEW, self.previews),
        ]
    }
}

/// The edits of the server as the places of the texts.
#[derive(Clone, Debug, Default)]
pub struct Renamed {
    old: String,
    new: String,
    documents: BTreeMap<String, (Arc<str>, Vec<Change>)>,
}

fn not_renamed(path: &str, message: String) -> ApiError {
    ApiError {
        code: "editor.not-renamed".into(),
        place: format!("document {path}"),
        message,
        expected: "the name of something that the project declares".into(),
        fix: "put the caret on another name, or type another new one".into(),
        source: None,
    }
}

/// The regular expression of the lines that have a word; `$` and `_` are of a word.
pub(super) fn stands_at(word: &str) -> String {
    format!(r"(^|[^\w$]){}($|[^\w$])", regex::escape(word))
}

/// The places of a word in a text; `$` and `_` are of a word.
fn places_of<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let is_of_it = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
    let found = text.match_indices(word);
    found
        .filter(move |(at, _)| {
            !text[..*at].ends_with(is_of_it) && !text[at + word.len()..].starts_with(is_of_it)
        })
        .map(|(at, word)| at..at + word.len())
}

impl Renamed {
    /// The places of the edits; an error when a text is another one than the server looked at.
    pub async fn read(
        documents: &DocumentService,
        edits: &[DocumentEdits],
        old: &str,
        new: &str,
    ) -> Result<Self, ApiError> {
        let mut read = Self {
            old: old.to_owned(),
            new: new.to_owned(),
            ..Self::default()
        };
        for of_one in edits {
            let path = &of_one.path;
            let text = documents.read(path.clone()).await?;
            let now = documents.text(path.clone()).map(|open| open.version);
            if of_one.version.is_some() && of_one.version != now {
                return Err(stale(path));
            }
            let lines = Lines::new(&text);
            let changes = of_one.edits.iter().map(|edit| {
                let start = lines.offset(&text, edit.range.start);
                let end = lines.offset(&text, edit.range.end);
                Change::code(start..end.max(start), edit.new_text.clone())
            });
            let changes = changes.collect();
            read.documents.insert(path.clone(), (text.into(), changes));
        }
        Ok(read)
    }

    /// The trees of the texts that are scripts.
    fn scripts<'a>(
        &'a self,
        documents: &'a DocumentService,
    ) -> impl Iterator<Item = (&'a str, Code, &'a [Change])> + 'a {
        let all = self.documents.iter();
        all.filter_map(|(path, (text, changes))| {
            let language = documents.language_of(path.clone());
            let code = Code::read(&language, text.clone())?;
            Some((path.as_str(), code, changes.as_slice()))
        })
    }

    /// What the new name meets.
    pub fn conflicts(&self, documents: &DocumentService) -> Vec<Conflict> {
        let mut found = Vec::new();
        for (path, code, changes) in self.scripts(documents) {
            // `{ a }` becomes `{ b: a }`: the name there is not another one.
            let is_renamed =
                |change: &&Change| change.group == Group::Code && change.new == self.new;
            let renamed = changes.iter().filter(is_renamed);
            let renamed: Vec<_> = renamed.map(|change| change.range.clone()).collect();
            let clashes = clashes(&code, &renamed, &self.new).into_iter();
            found.extend(clashes.map(|(range, clash)| {
                Conflict::of_a_name(path, &code.text, range, clash, &self.new)
            }));
        }
        found
    }

    /// The move of the file that has the name of the symbol, when it declares it and the new name is free.
    pub fn file(&self, documents: &DocumentService, paths: &ProjectPaths) -> Option<Move> {
        self.scripts(documents).find_map(|(path, code, changes)| {
            let mut declared = code.names.declarations();
            let is_declared = declared.any(|(_, declaration)| {
                let name = code.syntax.range(declaration.name);
                declaration.scope == code.syntax.root()
                    && code.syntax.kind(declaration.node) != Kind::Imported
                    && changes.iter().any(|change| change.range == name)
            });
            let name = is_declared.then(|| follows(last(path), &self.old, &self.new))??;
            let to = match directory(path) {
                "" => name,
                directory => format!("{directory}/{name}"),
            };
            let is_free = paths
                .resolve(&to)
                .is_ok_and(|file| file.symlink_metadata().is_err());
            is_free.then(|| Move {
                from: path.to_owned(),
                to,
                is_directory: false,
            })
        })
    }

    /// The files with their texts and what changes there.
    pub fn places(self) -> BTreeMap<String, (Arc<str>, Vec<Change>)> {
        self.documents
    }

    /// What waits for the person, who is asked about the conflicts.
    pub fn pending(self, conflicts: Vec<Conflict>) -> Pending {
        Pending {
            from: self.old.clone(),
            to: self.new.clone(),
            change: None,
            plan: self.plan(),
            conflicts,
        }
    }

    fn plan(self) -> Plan {
        let mut plan = Plan::default();
        for (path, (text, changes)) in self.documents {
            plan.add(path, text, changes);
        }
        plan
    }
}

/// The member that is named at a place: the name behind the `.`, or the string between `[` and `]`.
fn is_a_member(code: &Code, range: &Range<usize>) -> bool {
    let id = code.syntax.at(range);
    let role = code.syntax.role(id);
    let around = code
        .syntax
        .parent(id)
        .map(|around| code.syntax.kind(around));
    match around {
        Some(Kind::Member) => role == Role::Name,
        Some(Kind::Index) => role == Role::Index && code.syntax.kind(id) == Kind::String,
        _ => false,
    }
}

impl Services {
    /// The edits of the server for a new name.
    pub async fn renamed(&self, calls: &Calls, rename: &Rename) -> Result<Renamed, ApiError> {
        let path = &rename.path;
        let mut open = self.documents.open_documents().into_iter();
        let nothing = || {
            let nothing = rust_i18n::t!("editor.tools.nothing_to_rename").into_owned();
            not_renamed(path, nothing)
        };
        let document = open.find(|open| open.path == *path).ok_or_else(nothing)?;
        let check = calls.prepare_rename(&document, rename.position)?.await?;
        let Answer { provider, value } = check.ok_or_else(nothing)?;
        let refused = |message| not_renamed(path, calls.refusal(&provider, &message, "en"));
        let target = match value {
            RenameCheck::Possible(target) => target,
            RenameCheck::Refused(message) => return Err(refused(message)),
        };
        let text = self.documents.read(path.clone()).await?;
        let lines = Lines::new(&text);
        let own = lines.offset(&text, target.range.start)..lines.offset(&text, target.range.end);
        let old = text.get(own).unwrap_or(&target.placeholder).to_owned();
        let answer = calls.rename(&provider, &document, rename.position, &rename.new)?;
        let edits = match answer.await? {
            RenameAnswer::Edits(edits) => edits,
            RenameAnswer::Refused(message) => return Err(refused(message)),
        };
        Renamed::read(&self.documents, &edits, &old, &rename.new).await
    }

    /// All that a new name changes, with what it meets.
    pub async fn renaming(&self, calls: &Calls, rename: &Rename) -> Result<Pending, ApiError> {
        let mut renamed = self.renamed(calls, rename).await?;
        self.look_besides(&mut renamed, rename.besides).await?;
        let conflicts = renamed.conflicts(&self.documents);
        let change = match rename.besides.leaves_the_file {
            true => None,
            false => renamed.file(&self.documents, &self.paths),
        };
        let mut pending = renamed.pending(conflicts);
        if let Some(change) = &change {
            let references = Wanted {
                references: true,
                mentions: false,
            };
            pending.plan.join(self.moving(change, references).await?);
        }
        pending.change = change;
        Ok(pending)
    }

    /// Adds the places that the server says nothing of.
    async fn look_besides(&self, renamed: &mut Renamed, besides: Besides) -> Result<(), ApiError> {
        if !(besides.mentions || besides.texts || besides.dynamic) || renamed.old.is_empty() {
            return Ok(());
        }
        let expression = stands_at(&renamed.old);
        for name in self.candidates().with(&expression, &[], None).await? {
            let Ok(text) = self.documents.read(name.clone()).await else {
                continue; // a file that is no text, or is gone since
            };
            // Many files wait for their turn: another task of the core comes in between.
            futures_lite::future::yield_now().await;
            let language = self.documents.language_of(name.clone());
            let mut found = besides.places(&name, &language, &text, &renamed.old);
            if found.is_empty() {
                continue;
            }
            for change in &mut found {
                change.new.clone_from(&renamed.new);
            }
            let entry = renamed.documents.entry(name);
            let (_, changes) = entry.or_insert_with(|| (text.into(), Vec::new()));
            let known: Vec<_> = changes.iter().map(|change| change.range.clone()).collect();
            let is_new = |change: &Change| {
                let mut known = known.iter();
                !known.any(|own| own.start < change.range.end && change.range.start < own.end)
            };
            changes.extend(found.into_iter().filter(is_new));
        }
        Ok(())
    }
}

impl Besides {
    /// The places of a word in a text that are wanted, each in its group.
    pub(super) fn places(self, name: &str, language: &str, text: &str, word: &str) -> Vec<Change> {
        let code = Code::read(language, text.into());
        let is_a_script = code.is_some() || language == "vue";
        let structure = is_a_script.then(|| Structure::of(reads_as(name, language), text));
        let group = |range: &Range<usize>| {
            let Some(structure) = &structure else {
                return self.texts.then_some(Group::Texts);
            };
            // The quotes of `a['b']` are of the string.
            let member = code.as_ref().filter(|_| self.dynamic);
            if member.is_some_and(|code| is_a_member(code, range)) {
                return Some(Group::Dynamic);
            }
            let is_said = self.mentions && is_a_comment_or_a_string(structure, range.start);
            is_said.then_some(Group::Mentions)
        };
        let places = places_of(text, word);
        let places = places.filter_map(|range| {
            Some(Change {
                group: group(&range)?,
                ..Change::code(range, "")
            })
        });
        places.collect()
    }
}

/// Names for what is declared at a place: after its value and after its type.
pub fn suggestions(code: &Code, at: &Range<usize>) -> Vec<String> {
    let (syntax, names) = (&code.syntax, &code.names);
    let Some(declared) = names.declared(syntax.at(at)) else {
        return Vec::new();
    };
    let declaration = names.declaration(declared);
    let mut found: Vec<String> = Vec::new();
    let is_named = |id: &Id| {
        matches!(
            syntax.kind(*id),
            Kind::Declarator | Kind::Parameter | Kind::Field
        )
    };
    let Some(node) = Some(declaration.node).filter(is_named) else {
        return found;
    };
    let of_the_type = syntax
        .child(node, Role::Type)
        .filter(|of| syntax.kind(*of) == Kind::TypeName);
    if let Some(of) = of_the_type {
        let name = syntax.all(of, Role::Key).last();
        let name = name.or_else(|| syntax.child(of, Role::Name));
        // `profileService` and `service` of `UserProfileService`.
        let mut rest = name.map_or("", |name| code.of(name));
        while !rest.is_empty() {
            found.push(as_a_variable(rest));
            let next = rest
                .char_indices()
                .skip(1)
                .find(|(_, it)| it.is_uppercase());
            rest = next.map_or("", |(at, _)| &rest[at..]);
        }
    }
    found.extend(
        syntax
            .child(node, Role::Value)
            .map(|value| name_of(code, value)),
    );
    let old = code.of(declaration.name);
    let mut seen = HashSet::new();
    found.retain(|name| name != old && name.len() > 1 && seen.insert(name.clone()));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n46_nv139_the_words_besides_the_code() {
        let text =
            "// user of a user_id\nfunction f(a) { return a.user + a['user'] + 'the user'; }\n";
        let all = Besides {
            mentions: true,
            texts: true,
            dynamic: true,
            leaves_the_file: false,
        };
        let groups = |besides: Besides, name: &str, language: &str| {
            let places = besides.places(name, language, text, "user").into_iter();
            places
                .map(|change| (change.range.start, change.group))
                .collect::<Vec<_>>()
        };
        let member = text.find("a.user").unwrap() + 2;
        let string = text.find("['user").unwrap() + 2;
        let said = text.find("the user").unwrap() + 4;
        assert_eq!(
            groups(all, "a.ts", "typescript"),
            [
                (3, Group::Mentions),
                (member, Group::Dynamic),
                (string, Group::Dynamic),
                (said, Group::Mentions)
            ]
        );
        let only = Besides {
            mentions: true,
            ..Besides::default()
        };
        assert_eq!(
            groups(only, "a.ts", "typescript"),
            [
                (3, Group::Mentions),
                (string, Group::Mentions),
                (said, Group::Mentions)
            ]
        );
        assert_eq!(groups(only, "a.md", "markdown"), []);
        let texts = Besides {
            texts: true,
            ..Besides::default()
        };
        assert_eq!(groups(texts, "a.md", "markdown").len(), 4);
        assert_eq!(groups(texts, "a.ts", "typescript"), []);
    }

    #[test]
    fn n46_nv139_the_names_that_are_suggested() {
        let suggested = |text: &str, name: &str| {
            let code = Code::read("typescript", text.into()).unwrap();
            let at = text.find(name).unwrap();
            suggestions(&code, &(at..at + name.len()))
        };
        assert_eq!(
            suggested("let x: UserProfileService = make();", "x"),
            ["userProfileService", "profileService", "service", "make"]
        );
        assert_eq!(suggested("const x = getUser();", "x"), ["user"]);
        assert_eq!(suggested("function f(x: Date) {}", "x"), ["date"]);
        assert_eq!(suggested("class X {}", "X"), [""; 0]);
        assert_eq!(suggested("const user = getUser();", "user"), [""; 0]);
    }
}
