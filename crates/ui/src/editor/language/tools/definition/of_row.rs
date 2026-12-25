//! Quick Definition in the list of completion (N4, NV-21): the code of what the chosen row stands for. The text does not
//! have the name yet, so there is no place to ask a language server about. The row says enough to find the declaration
//! among the symbols of the file and of the project: the name, what the name is in — `Shop.open()` —, the module it is
//! imported from.

use std::time::Duration;

use webcyclone_core::{
    SearchResults, SearchUpdate,
    api::{
        languages::{DocumentSymbol, Location, SymbolKind},
        search::{SearchKind, SearchOptions, SearchResult, SearchTarget},
    },
};

use super::{
    super::{Found, Services, ask, asked},
    Definitions, once,
};
use crate::editor::{Editor, language};

/// How long the sources of the symbols are waited for, and how many symbols each of them gives.
const LIMIT: Duration = Duration::from_secs(5);
const MOST: u32 = 200;

/// Asks for the declaration of the chosen row. `false`: there is no list.
pub(in crate::editor) fn ask_of_the_row(editor: &mut Editor, search: SearchResults) -> bool {
    let Some((services, asked)) = asked(editor) else {
        return false;
    };
    let Some(here) = language::here(editor) else {
        return false;
    };
    let Some(list) = &editor.language.list else {
        return false;
    };
    let Some((row, item)) = list.chosen_index().zip(list.chosen()) else {
        return false;
    };
    let range = language::word_start(&here.text, here.caret)..here.caret;
    // A template of the program is declared nowhere.
    let is_a_name =
        item.own.is_none() && !matches!(item.item.kind, SymbolKind::Text | SymbolKind::Keyword);
    let details = item.details.as_ref().map(|(_, details)| details.clone());
    let calls = &services.calls;
    let resolving = match details {
        Some(_) => None,
        None => calls
            .resolve_completion(&list.provider, &asked.record, &item.item.data)
            .ok(),
    };
    let symbols = calls.document_symbols(&asked.record).ok();
    let (name, said, module) = (
        item.item.label.clone(),
        item.item.detail.clone(),
        item.item.origin.clone(),
    );
    ask(editor, move |_| async move {
        let mut places = Vec::new();
        if is_a_name {
            let details = match (details, resolving) {
                (None, Some(resolving)) => resolving.await.ok(),
                (details, _) => details,
            };
            let said = details.and_then(|details| details.detail).or(said);
            let wanted = Wanted::new(&name, said.as_deref(), module);
            // A name with a module is not of this file.
            if wanted.module.is_none()
                && let Some(symbols) = symbols
            {
                let answer = symbols.await.ok().flatten();
                let symbols = answer.map(|answer| answer.value).unwrap_or_default();
                let path = &asked.record.path;
                places.extend(wanted.in_the_file(&symbols).map(|symbol| Location {
                    path: path.clone(),
                    range: symbol.selection,
                }));
            }
            if places.is_empty() {
                places = wanted.among(&found(&services, &search, &name).await);
            }
        }
        Found::Definitions(Definitions {
            version: asked.record.version,
            range,
            name,
            places: once(places),
            row: Some(row),
            is_first: true,
            is_last: true,
        })
    });
    true
}

/// The symbols of the project with a name like this one.
async fn found(services: &Services, search: &SearchResults, name: &str) -> Vec<SearchResult> {
    let options = SearchOptions {
        directory: None,
        match_case: true,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    let Ok(mut run) = search.start(SearchKind::Symbols, name, MOST, &options) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let reading = async {
        while let Some(update) = run.next().await {
            if let SearchUpdate::Results { results, .. } = update {
                found.extend(results);
            }
        }
    };
    futures_lite::future::or(reading, services.runtime.timer(LIMIT)).await;
    found
}

/// What the row says of the declaration.
#[derive(Debug, PartialEq)]
struct Wanted {
    name: String,
    /// The class or the interface the name is of.
    of: Option<String>,
    /// The module it is imported from.
    module: Option<String>,
}

impl Wanted {
    /// `said` is what the provider says of the item: `(method) Shop<T>.open(): void`.
    fn new(name: &str, said: Option<&str>, module: Option<String>) -> Self {
        Self {
            name: name.to_owned(),
            of: said.and_then(|said| owner_in(said, name)),
            module: module.filter(|module| !module.is_empty()),
        }
    }

    /// The symbols of the file that may be it. A name that is of nothing is none of a class.
    fn in_the_file<'a>(
        &'a self,
        symbols: &'a [DocumentSymbol],
    ) -> impl Iterator<Item = &'a DocumentSymbol> {
        let named = symbols.iter().enumerate();
        let named = named.filter(|(_, symbol)| symbol.name == self.name);
        let own = named.filter(|(at, symbol)| {
            // A provider gives what is around a symbol before it (`languages.wit`).
            let mut before = symbols[..*at].iter().rev();
            let around = before.find(|it| it.depth < symbol.depth);
            match (&self.of, around) {
                (Some(of), around) => around.is_some_and(|around| around.name == *of),
                (None, Some(around)) => {
                    !matches!(around.kind, SymbolKind::Class | SymbolKind::Interface)
                }
                (None, None) => true,
            }
        });
        own.map(|(_, symbol)| symbol)
    }

    /// The places of the symbols of the project that are it: of the owner, of the module. A module may give what another
    /// one declares: without one of the module itself, all that are of nothing.
    fn among(&self, found: &[SearchResult]) -> Vec<Location> {
        let named = found.iter().filter(|result| result.label == self.name);
        let named = named.filter_map(|result| match &result.target {
            SearchTarget::Location(place) => Some((owner_of(result, place), place)),
            SearchTarget::File(_) | SearchTarget::Command(_) => None,
        });
        let own: Vec<&Location> = named
            .filter(|(owner, _)| match &self.of {
                Some(of) => *owner == Some(of.as_str()),
                None => owner.is_none(),
            })
            .map(|(_, place)| place)
            .collect();
        let is_of_the_module = |place: &Location| {
            let module = self.module.as_deref();
            module.is_some_and(|module| is_the_module(&place.path, module))
        };
        let of_the_module = own.iter().filter(|place| is_of_the_module(place));
        let of_the_module: Vec<Location> = of_the_module.map(|place| (*place).clone()).collect();
        match of_the_module.is_empty() {
            true => own.into_iter().cloned().collect(),
            false => of_the_module,
        }
    }
}

/// What a symbol of the project is in: the search says it before the path, `Shop · src/shop.ts`.
fn owner_of<'a>(result: &'a SearchResult, place: &Location) -> Option<&'a str> {
    let detail = result
        .detail
        .as_deref()?
        .strip_suffix(place.path.as_str())?;
    Some(detail.trim_end_matches([' ', '·'])).filter(|owner| !owner.is_empty())
}

/// What the name is of in the words of a provider: `Shop` in `(method) Shop<T>.open(): void`.
fn owner_in(said: &str, name: &str) -> Option<String> {
    let is_of_a_name = |char: char| char.is_alphanumeric() || matches!(char, '_' | '$' | '#');
    let whole = said.match_indices(name).find(|(at, _)| {
        !said[..*at].ends_with(is_of_a_name) && !said[at + name.len()..].starts_with(is_of_a_name)
    });
    let mut before = said[..whole?.0].strip_suffix('.')?;
    // The types that the owner is given: `Map<string, Set<number>>`.
    if before.ends_with('>') {
        let mut depth = 0_usize;
        let start = before.char_indices().rev().find(|(_, char)| {
            match char {
                '>' => depth += 1,
                '<' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        before = &before[..start?.0];
    }
    let owner = before.rsplit(|char| !is_of_a_name(char)).next()?;
    (!owner.is_empty()).then(|| owner.to_owned())
}

/// Whether a file is a module as an import names it: `./format`, `@/lib/format`, `react`.
fn is_the_module(path: &str, module: &str) -> bool {
    let of_a_package = |directory: &str| path.contains(&format!("node_modules/{directory}/"));
    if of_a_package(module) || of_a_package(&format!("@types/{module}")) {
        return true;
    }
    let last = module.rsplit('/').next().unwrap_or(module);
    let mut parts = path.rsplit('/');
    let file = parts.next().unwrap_or_default();
    let stem = file.split('.').next().unwrap_or(file);
    stem == last.split('.').next().unwrap_or(last)
        || stem == "index" && parts.next().is_some_and(|directory| directory == last)
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    /// N4: the words of a provider say what the name is of.
    #[test]
    fn n4_nv21_the_owner_of_a_name() {
        for (said, name, expected) in [
            ("(method) Shop.open(): void", "open", Some("Shop")),
            (
                "(method) Map<string, Set<number>>.get(key: string): Set<number>",
                "get",
                Some("Map"),
            ),
            (
                "(property) React.Shape.width: number",
                "width",
                Some("Shape"),
            ),
            ("const openAll: Shop.open", "openAll", None),
            ("function open(shop: Shop): void", "open", None),
            ("(alias) class reopen.open", "open", Some("reopen")),
            ("void", "open", None),
        ] {
            assert_eq!(owner_in(said, name).as_deref(), expected, "{said}");
        }
    }

    /// N4: a module is a file, the `index` of a directory or a package.
    #[test]
    fn n4_nv21_the_file_of_a_module() {
        for (path, module, expected) in [
            ("src/utils/format.ts", "./utils/format", true),
            ("src/utils/format.ts", "@/utils/format.js", true),
            ("src/format/index.ts", "../format", true),
            ("src/utils/formats.ts", "./format", false),
            ("node_modules/react/cjs/x.d.ts", "react", true),
            ("node_modules/@types/react/ts5.0/x.d.ts", "react", true),
            ("node_modules/reactive/x.d.ts", "react", false),
        ] {
            assert_eq!(is_the_module(path, module), expected, "{path} {module}");
        }
    }

    fn at(line: u32) -> Range {
        Range::at(Position::new(line, 0))
    }

    /// N4: in the file a member is of its class only, and a name of nothing is no member.
    #[test]
    fn n4_nv21_the_symbols_of_the_file() {
        let symbol = |name: &str, kind, depth, line| DocumentSymbol {
            name: name.into(),
            detail: None,
            kind,
            depth,
            range: at(line),
            selection: at(line),
        };
        let symbols = [
            symbol("Shop", SymbolKind::Class, 0, 0),
            symbol("open", SymbolKind::Method, 1, 1),
            symbol("Door", SymbolKind::Interface, 0, 2),
            symbol("close", SymbolKind::Method, 1, 3),
            symbol("open", SymbolKind::Method, 1, 4),
            symbol("main", SymbolKind::Function, 0, 5),
            symbol("open", SymbolKind::Constant, 1, 6),
            symbol("open", SymbolKind::Function, 0, 7),
        ];
        let lines = |said: Option<&str>| -> Vec<u32> {
            let wanted = Wanted::new("open", said, None);
            let there = wanted.in_the_file(&symbols);
            there.map(|symbol| symbol.selection.start.line).collect()
        };
        assert_eq!(lines(Some("(method) Door.open(): void")), [4]);
        assert_eq!(lines(Some("(method) Shop.open(): void")), [1]);
        assert_eq!(lines(Some("(method) Gate.open(): void")), [0_u32; 0]);
        assert_eq!(lines(None), [6, 7]);
    }

    /// N4: in the project the owner and then the module say which of the symbols of one name it is.
    #[test]
    fn n4_nv21_the_symbols_of_the_project() {
        let result = |label: &str, owner: &str, path: &str| SearchResult {
            label: label.into(),
            matches: Vec::new(),
            detail: Some(match owner {
                "" => path.to_owned(),
                owner => format!("{owner} · {path}"),
            }),
            icon: None,
            rank: 0,
            target: SearchTarget::Location(Location {
                path: path.into(),
                range: at(0),
            }),
        };
        let found = [
            result("open", "Shop", "src/shop.ts"),
            result("open", "Door", "src/door.ts"),
            result("open", "", "src/files.ts"),
            result("open", "", "src/ports.ts"),
            result("openAll", "", "src/ports.ts"),
        ];
        let paths = |said: Option<&str>, module: Option<&str>| -> Vec<String> {
            let wanted = Wanted::new("open", said, module.map(str::to_owned));
            let places = wanted.among(&found).into_iter();
            places.map(|place| place.path).collect()
        };
        assert_eq!(paths(Some("Door.open(): void"), None), ["src/door.ts"]);
        assert_eq!(paths(Some("Gate.open(): void"), None), [""; 0]);
        assert_eq!(paths(None, Some("./ports")), ["src/ports.ts"]);
        assert_eq!(
            paths(None, Some("./all")),
            ["src/files.ts", "src/ports.ts"],
            "the module gives what another one declares"
        );
        assert_eq!(paths(None, None), ["src/files.ts", "src/ports.ts"]);
    }
}
