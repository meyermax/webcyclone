//! Who uses what is about to be deleted (N50, NV-152, NV-45, UI-63, UI-69, docs/decisions/0187): the files that name a
//! file or a directory, and the places that say a symbol. The code of the symbol itself does not count, and an `import`
//! that nothing else needs goes with it.

use std::{collections::BTreeMap, ops::Range, sync::Arc};

use webcyclone_core::{
    Calls,
    api::{
        commands::{Argument, Parameter},
        documents::Documents as _,
        errors::ApiError,
        languages::{Location, Target},
        positions::Lines,
        text::Position,
        values::{Value, ValueKind},
    },
};

use super::{
    asked::{MENTIONS, said},
    code::Code,
    moving::{Services, Wanted},
    paths::{Move, directory, last},
    plan::{Change, Group, Plan},
    preview::Pending,
    removal::{Declared, declared_at, is_known_outside, item_at, out_of_a_list},
    symbol::{Besides, CHARACTER, LINE, Rename, stands_at},
};
use crate::editor::{files::tabs::is_in, plugin::PATH};

/// Deletes the symbol that is declared at a place of an open document: `path`, `line`, `character`. The dialog of Safe
/// Delete runs it.
pub const DELETE_SYMBOL: &str = "editor.delete-symbol";

/// The parameters of [`DELETE_SYMBOL`].
pub fn parameters() -> Vec<Parameter> {
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    vec![
        parameter(PATH, ValueKind::Text, true),
        parameter(LINE, ValueKind::Integer, true),
        parameter(CHARACTER, ValueKind::Integer, true),
        parameter(MENTIONS, ValueKind::Boolean, false),
    ]
}

/// The arguments of [`DELETE_SYMBOL`].
pub fn arguments(path: &str, position: Position, mentions: bool) -> Vec<Argument> {
    let number = |name: &str, value: u32| Argument::new(name, Value::Integer(value.into()));
    vec![
        Argument::new(PATH, path),
        number(LINE, position.line),
        number(CHARACTER, position.character),
        Argument::new(MENTIONS, Value::Boolean(mentions)),
    ]
}

/// What the deletion of a symbol does, and who uses it still.
#[derive(Clone, Debug)]
pub struct Deleted {
    pub pending: Pending,
    pub used: Vec<Location>,
}

/// The places that say a symbol, by the files.
type Said = BTreeMap<String, (Arc<str>, Vec<Range<usize>>)>;

fn is_inside(range: &Range<usize>, of: &[Range<usize>]) -> bool {
    let mut of = of.iter();
    of.any(|own| own.start <= range.start && range.end <= own.end)
}

/// The changes of a deletion and the places that are left: the lines of `import` and `export` of a file go when the file
/// says the name nowhere else.
fn sorted_out(
    said: Said,
    own: (&str, &Declared),
    language_of: impl Fn(&str) -> String,
) -> (Plan, Vec<Location>) {
    let mut plan = Plan::default();
    let mut used = Vec::new();
    for (path, (text, ranges)) in said {
        let parts: &[Range<usize>] = if path == own.0 { &own.1.parts } else { &[] };
        let mut changes: Vec<Change> = parts
            .iter()
            .map(|it| Change::code(it.clone(), ""))
            .collect();
        let outside = ranges.into_iter().filter(|range| !is_inside(range, parts));
        let mut outside: Vec<Range<usize>> = outside.collect();
        outside.sort_by_key(|range| (range.start, range.end));
        outside.dedup();
        let code = Code::read(&language_of(&path), text.clone());
        let items = code.as_ref().map(|code| {
            let items = outside.iter().map(|range| item_at(code, range));
            items.collect::<Option<Vec<_>>>()
        });
        match (code, items.flatten()) {
            (Some(code), Some(items)) => {
                let items = items.into_iter();
                changes.extend(items.map(|item| Change::code(out_of_a_list(&code, item), "")));
            }
            _ => {
                let lines = Lines::new(&text);
                used.extend(outside.into_iter().map(|range| Location {
                    path: path.clone(),
                    range: lines.range(&text, range),
                }));
            }
        }
        plan.add(path, text, changes);
    }
    (plan, used)
}

/// A name beside a file that no file has: what names the file is what would change with it.
fn beside(from: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let mut name = format!("moved-{}", last(from));
    loop {
        let path = match directory(from) {
            "" => name.clone(),
            directory => format!("{directory}/{name}"),
        };
        if !is_taken(&path) {
            return path;
        }
        name = format!("moved-{name}");
    }
}

impl Services {
    /// The places that name a file or a directory: the ones that would change if it moved.
    pub(super) async fn naming(
        &self,
        name: &str,
        is_directory: bool,
        wanted: Wanted,
    ) -> Result<Plan, ApiError> {
        let is_taken = |path: &str| {
            let file = self.paths.resolve(path);
            file.is_ok_and(|file| file.symlink_metadata().is_ok())
        };
        let change = Move {
            from: name.to_owned(),
            to: beside(name, is_taken),
            is_directory,
        };
        self.moving(&change, wanted).await
    }

    /// The places that name a file or a directory, or something in it, from outside of it.
    pub async fn usages_of_a_file(
        &self,
        name: &str,
        is_directory: bool,
        mentions: bool,
    ) -> Result<Vec<Location>, ApiError> {
        let wanted = Wanted {
            references: true,
            mentions,
        };
        let plan = self.naming(name, is_directory, wanted).await?;
        let outside = plan.documents.into_iter();
        let outside = outside.filter(|document| !is_in(&document.name, name));
        let usages = outside.flat_map(|document| {
            let lines = Lines::new(&document.text);
            let places = document.changes.into_iter().map(|change| Location {
                path: document.name.clone(),
                range: lines.range(&document.text, change.range),
            });
            places.collect::<Vec<_>>()
        });
        Ok(usages.collect())
    }

    /// The deletion of the symbol at a place, by the arguments of [`DELETE_SYMBOL`]; `None`: nothing that can be deleted
    /// is declared there.
    pub async fn deleting(
        &self,
        calls: &Calls,
        args: &[Argument],
    ) -> Result<Option<Deleted>, ApiError> {
        // The place is said as the one of a rename is.
        let Rename { path, position, .. } = Rename::of(args);
        let mentions = said(args, MENTIONS).unwrap_or_default();
        let text: Arc<str> = self.documents.read(path.clone()).await?.into();
        let lines = Lines::new(&text);
        let language = self.documents.language_of(path.clone());
        let Some(code) = Code::read(&language, text.clone()) else {
            return Ok(None);
        };
        let Some(declared) = declared_at(&code, lines.offset(&text, position)) else {
            return Ok(None);
        };
        let name = code.of(declared.name).to_owned();
        let own = code.syntax.range(declared.name);
        let mut places = Said::new();
        let mut here = Vec::new();
        match is_known_outside(&code, &declared) {
            true => {
                let mut open = self.documents.open_documents().into_iter();
                if let Some(document) = open.find(|open| open.path == path) {
                    let at = lines.range(&text, own.clone()).start;
                    let answer = calls.locate(&document, at, Target::Usages)?.await?;
                    let found = answer.map(|answer| answer.value).unwrap_or_default();
                    self.take_in(&mut places, found).await?;
                }
            }
            false => {
                let usages = declared.of.map(|of| code.names.usages(of));
                let usages = usages.unwrap_or_default().iter();
                here.extend(usages.map(|usage| code.syntax.range(*usage)));
            }
        }
        let of_it = places.entry(path.clone());
        let (_, ranges) = of_it.or_insert_with(|| (text.clone(), Vec::new()));
        ranges.extend(here);
        ranges.retain(|range| *range != own);
        let language_of = |path: &str| self.documents.language_of(path.to_owned());
        let (plan, mut used) = sorted_out(places, (&path, &declared), language_of);
        if mentions {
            used.extend(self.mentions_of(&name, (&path, &declared)).await?);
        }
        let pending = Pending {
            from: name,
            to: String::new(),
            change: None,
            plan,
            conflicts: Vec::new(),
        };
        Ok(Some(Deleted { pending, used }))
    }

    /// The texts of the places that the server gave.
    async fn take_in(&self, places: &mut Said, found: Vec<Location>) -> Result<(), ApiError> {
        for place in found {
            if !places.contains_key(&place.path) {
                let text = self.documents.read(place.path.clone()).await?;
                places.insert(place.path.clone(), (text.into(), Vec::new()));
            }
            if let Some((text, ranges)) = places.get_mut(&place.path) {
                let lines = Lines::new(text);
                let start = lines.offset(text, place.range.start);
                let end = lines.offset(text, place.range.end);
                ranges.push(start..end.max(start));
            }
        }
        Ok(())
    }

    /// The comments and the strings of the project that have the name, outside of what goes.
    async fn mentions_of(
        &self,
        name: &str,
        own: (&str, &Declared),
    ) -> Result<Vec<Location>, ApiError> {
        let besides = Besides {
            mentions: true,
            ..Besides::default()
        };
        let mut found = Vec::new();
        for path in self.candidates().with(&stands_at(name), &[], None).await? {
            let Ok(text) = self.documents.read(path.clone()).await else {
                continue; // a file that is no text, or is gone since
            };
            futures_lite::future::yield_now().await;
            let language = self.documents.language_of(path.clone());
            let parts: &[Range<usize>] = if path == own.0 { &own.1.parts } else { &[] };
            let lines = Lines::new(&text);
            let places = besides.places(&path, &language, &text, name).into_iter();
            let places = places.filter(|change| {
                change.group == Group::Mentions && !is_inside(&change.range, parts)
            });
            found.extend(places.map(|change| Location {
                path: path.clone(),
                range: lines.range(&text, change.range),
            }));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n50_a_name_beside_a_file_is_free() {
        let is_taken = |path: &str| path == "src/moved-a.ts";
        assert_eq!(beside("a.ts", is_taken), "moved-a.ts");
        assert_eq!(beside("src/a.ts", is_taken), "src/moved-moved-a.ts");
    }

    /// The texts after the deletion of the first `a` of the first text, and the places that use it still. Every `a` that
    /// stands alone is said.
    fn deleted(texts: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
        let read = |text: &str| Code::read("typescript", text.into()).unwrap();
        let (path, text) = texts[0];
        let code = read(text);
        let word = regex::Regex::new(r"\ba\b").unwrap();
        let first = word.find(text).unwrap().start();
        let declared = declared_at(&code, first).unwrap();
        let own = code.syntax.range(declared.name);
        let said = texts.iter().map(|(name, text)| {
            let ranges = word.find_iter(text).map(|found| found.range());
            let ranges = ranges.filter(|range| *name != path || *range != own);
            ((*name).to_owned(), (Arc::from(*text), ranges.collect()))
        });
        let (plan, used) = sorted_out(said.collect(), (path, &declared), |_| "typescript".into());
        let after = plan.documents.iter().map(|document| {
            let mut text = document.text.to_string();
            for change in document.changes.iter().rev() {
                text.replace_range(change.range.clone(), &change.new);
            }
            format!("{}: {text}", document.name)
        });
        let used = used.iter().map(|place| {
            let start = place.range.start;
            format!("{}:{}:{}", place.path, start.line, start.character)
        });
        (after.collect(), used.collect())
    }

    #[test]
    fn n50_nv152_the_imports_that_nothing_needs_go_with_the_symbol() {
        // What the function says of itself is no usage.
        let own = "export function a() { a(); }\nexport const b = 1;\n";
        let (after, used) = deleted(&[
            ("a.ts", own),
            ("b.ts", "import { a, b } from './x';\nb;\n"),
            ("c.ts", "import { a } from './x';\nd();\n"),
        ]);
        assert_eq!(
            after,
            [
                "a.ts: export const b = 1;\n",
                "b.ts: import { b } from './x';\nb;\n",
                "c.ts: d();\n"
            ]
        );
        assert_eq!(used, [""; 0]);
        let (after, used) = deleted(&[
            ("a.ts", "const a = 1;\nexport { a };\n"),
            ("b.ts", "import { a } from './x';\na();\n"),
            ("c.ts", "export { a } from './x';\n"),
        ]);
        assert_eq!(after, ["a.ts: "]);
        assert_eq!(used, ["b.ts:0:9", "b.ts:1:0", "c.ts:0:9"]);
    }
}
