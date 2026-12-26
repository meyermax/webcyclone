//! What the editor knows of a file of requests as of any other code (RN-96): the names that may stand at the caret and the
//! symbols of the file, for the list of completion, Structure and File Structure. The plugin `editor` is the provider of
//! the language; the rules are in `webcyclone_core::http`.

use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

use webcyclone_core::{
    ProjectPaths,
    api::{
        BoxFuture,
        languages::{DocumentSymbol, SymbolKind},
        manifest::Contribution,
    },
    http::{self, HttpFile},
    offers::Offers,
};

use super::{LANGUAGE, LONGEST, work::environments};
use crate::{
    editor::language::{
        simple::{Rules, range_of},
        windows::LanguageWindows,
    },
    projects,
};

const PROVIDER: &str = "editor.http";
/// A name such as `Content-Type`, an address or a variable goes on after any of them.
const TRIGGERS: [&str; 7] = ["-", "/", "{", "@", ":", ".", " "];

pub fn provider() -> Contribution {
    crate::editor::language::simple::provider(PROVIDER, LANGUAGE, &TRIGGERS)
}

/// The rules: they read the documents that are open, and the files with the environments beside them.
pub struct HttpLanguage {
    pub windows: LanguageWindows,
    pub paths: Arc<ProjectPaths>,
}

impl HttpLanguage {
    /// The names of the variables of the environments for a file. A disk that does not answer holds a thread of its own.
    async fn variables(&self, path: &str) -> BTreeSet<String> {
        let root = self.paths.root().to_owned();
        let file: PathBuf = root.join(path);
        let (says, names) = async_channel::bounded(1);
        projects::aside(move || {
            let directory = file.parent().unwrap_or(&root);
            // What is wrong in them is said when a request is sent.
            let read = environments(&root, directory).unwrap_or_default();
            let _ = says.try_send(read.variables());
        });
        names.recv().await.unwrap_or_default()
    }
}

impl Rules for HttpLanguage {
    fn text_of(&self, path: &str) -> Option<String> {
        let open = self.windows.shared()?.documents.store().get(path)?;
        Some(open.text.text()).filter(|text| text.len() <= LONGEST)
    }

    fn offers<'a>(
        &'a self,
        path: &'a str,
        text: &'a str,
        at: usize,
    ) -> BoxFuture<'a, Option<Offers>> {
        Box::pin(async move {
            let variables = self.variables(path).await;
            http::offers(text, &http::parse(text), at, &variables)
        })
    }

    fn symbols(&self, _path: &str, text: &str) -> Vec<DocumentSymbol> {
        symbols(text, &http::parse(text))
    }
}

/// The variables and the requests of a file, in the order of the text.
fn symbols(text: &str, file: &HttpFile) -> Vec<DocumentSymbol> {
    let range = |range: &std::ops::Range<usize>| range_of(text, range);
    let variables = file.variables.iter().map(|variable| {
        let whole = variable.name.range.start..variable.value.range.end;
        let symbol = DocumentSymbol {
            name: variable.name.text.clone(),
            detail: Some(variable.value.text.clone()),
            kind: SymbolKind::Variable,
            depth: 0,
            range: range(&whole),
            selection: range(&variable.name.range),
        };
        (whole.start, symbol)
    });
    let requests = file.requests.iter().map(|request| {
        let asks = format!("{} {}", request.verb(), request.address.text);
        let selection = match (&request.name, request.method.text.is_empty()) {
            (Some(name), _) => &name.range,
            (None, true) => &request.address.range,
            (None, false) => &request.method.range,
        };
        let symbol = DocumentSymbol {
            name: request.title(),
            detail: request.name.is_some().then_some(asks),
            kind: SymbolKind::Function,
            depth: 0,
            range: range(&request.range),
            selection: range(selection),
        };
        (selection.start, symbol)
    });
    let mut all: Vec<(usize, DocumentSymbol)> = variables.chain(requests).collect();
    all.sort_by_key(|(start, _)| *start);
    all.into_iter().map(|(_, symbol)| symbol).collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::Range;

    use super::*;
    use crate::editor::language::simple::items;

    /// R27, RN-96: Structure has the variables and the requests in the order of the text; one with a name says what it
    /// asks beside it, and the caret goes to the name.
    #[test]
    fn r27_rn96_the_symbols_of_a_file() {
        let text = "@host = a\n### List\nGET {{host}}/items\n\n###\n{{host}}/users\n";
        let found = symbols(text, &http::parse(text));
        let said: Vec<(&str, Option<&str>, u32, u32)> = found
            .iter()
            .map(|symbol| {
                let at = symbol.selection.start;
                let detail = symbol.detail.as_deref();
                (symbol.name.as_str(), detail, at.line, at.character)
            })
            .collect();
        let expected = [
            ("host", Some("a"), 0, 1),
            ("List", Some("GET {{host}}/items"), 1, 4),
            ("GET {{host}}/users", None, 5, 0),
        ];
        assert_eq!(said, expected);
        assert_eq!(found[1].range.start.line, 1);
        assert_eq!(found[1].range.end.line, 4);
    }

    /// R27, RN-96: only the last word of a name is compared and put in, over the rest of the one that is there.
    #[test]
    fn r27_rn96_an_item_of_the_list() {
        let text = "GET a\nContent-Tx";
        let at = text.len() - 1;
        let found = http::offers(text, &http::parse(text), at, &Default::default()).unwrap();
        let items = items(text, at, found);
        let item = items.iter().find(|item| item.label == "Content-Type");
        let item = item.unwrap();
        let edit = item.edit.as_ref().unwrap();
        assert_eq!(item.filter_text.as_deref(), Some("Type"));
        assert_eq!(edit.new_text, "Type: ");
        let columns = |range: Range| (range.start.character, range.end.character);
        assert_eq!(
            (columns(edit.insert), columns(edit.replace)),
            ((8, 9), (8, 10))
        );
    }
}
