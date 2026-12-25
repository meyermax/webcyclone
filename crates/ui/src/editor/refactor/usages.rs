//! Who says something that is declared (N50, N48, docs/decisions/0187): the text alone knows it when nothing outside can
//! say it, the server when others can.

use std::{collections::BTreeMap, ops::Range, sync::Arc};

use rust_i18n::t;
use webcyclone_core::{
    Calls,
    api::{
        documents::Documents as _,
        errors::ApiError,
        languages::{Location, Target},
        positions::Lines,
    },
};

use super::{
    code::Code,
    moving::Services,
    removal::{Declared, is_known_outside},
};

/// The places that say something, by the files.
pub type Said = BTreeMap<String, (Arc<str>, Vec<Range<usize>>)>;

/// The server knows nothing of a name that other files can say: what is done would miss them.
pub(super) fn not_known(path: &str, name: &str) -> ApiError {
    ApiError {
        code: "editor.usages-not-known".into(),
        place: format!("document {path}"),
        message: t!("editor.refactor.usages_not_known", name = name).into_owned(),
        expected: "a language server that knows the project".into(),
        fix: "wait until the language server is ready, then run the refactoring again".into(),
        source: None,
    }
}

impl Services {
    /// The places that say what the text of `path` declares, without its own name. The file itself is always there.
    pub(super) async fn said(
        &self,
        calls: &Calls,
        path: &str,
        code: &Code,
        declared: &Declared,
    ) -> Result<Said, ApiError> {
        let own = code.syntax.range(declared.name);
        let mut said = Said::new();
        let mut here = Vec::new();
        if is_known_outside(code, declared) {
            let not_known = || not_known(path, code.of(declared.name));
            let mut open = self.documents.open_documents().into_iter();
            let document = open.find(|open| open.path == path).ok_or_else(not_known)?;
            let at = Lines::new(&code.text).range(&code.text, own.clone()).start;
            let answer = calls.locate(&document, at, Target::Usages)?.await?;
            // A server that knows the name says at least where it is declared.
            let found = answer.map(|answer| answer.value).unwrap_or_default();
            if found.is_empty() {
                return Err(not_known());
            }
            self.take_in(&mut said, found).await?;
        } else {
            let usages = declared.of.map(|of| code.names.usages(of));
            let usages = usages.unwrap_or_default().iter();
            here.extend(usages.map(|usage| code.syntax.range(*usage)));
        }
        let of_the_file = said.entry(path.to_owned());
        let (_, ranges) = of_the_file.or_insert_with(|| (code.text.clone(), Vec::new()));
        ranges.extend(here);
        ranges.retain(|range| *range != own);
        for (_, ranges) in said.values_mut() {
            ranges.sort_by_key(|range| (range.start, range.end));
            ranges.dedup();
        }
        Ok(said)
    }

    /// The texts of the places that the server gave.
    pub(super) async fn take_in(
        &self,
        said: &mut Said,
        found: Vec<Location>,
    ) -> Result<(), ApiError> {
        for place in found {
            if !said.contains_key(&place.path) {
                let text = self.documents.read(place.path.clone()).await?;
                said.insert(place.path.clone(), (text.into(), Vec::new()));
            }
            if let Some((text, ranges)) = said.get_mut(&place.path) {
                let lines = Lines::new(text);
                let start = lines.offset(text, place.range.start);
                let end = lines.offset(text, place.range.end);
                ranges.push(start..end.max(start));
            }
        }
        Ok(())
    }
}
