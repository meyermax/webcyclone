//! The levels of the trees of files (N54, NV-191, docs/decisions/0186): what a file imports and who imports it. No
//! language server is asked: the names of the modules are read in the texts, by the rules the refactorings have for them.

use rust_i18n::t;
use webcyclone_core::api::{
    code_insight::HierarchyItem,
    documents::Documents as _,
    errors::ApiError,
    languages::{Location, SymbolKind},
    positions::Lines,
    text::{Position, Range},
};

use super::tree::Found;
use crate::editor::{
    refactor::{
        moving::Services,
        paths::{files_named, last},
        specifiers::{Called, reads_as, specifiers},
    },
    structure::Structure,
};

/// A file of the project, as a row of a tree or what a tree is about.
pub fn file(path: &str) -> HierarchyItem {
    HierarchyItem {
        name: last(path).to_owned(),
        kind: SymbolKind::File,
        detail: None,
        location: Location {
            path: path.to_owned(),
            range: Range::at(Position::new(0, 0)),
        },
        data: path.to_owned(),
    }
}

/// Puts a place to the row it belongs to: a file may be named several times.
fn add(found: &mut Vec<Found>, item: HierarchyItem, place: Range) {
    let same = |(there, _): &&mut Found| there.name == item.name && there.data == item.data;
    match found.iter_mut().find(same) {
        Some((_, places)) => places.push(place),
        None => found.push((item, vec![place])),
    }
}

/// What a file imports, in the order of its text: the files of the project, the packages, and the modules that are not
/// there.
pub(super) async fn imports(services: &Services, path: &str) -> Result<Vec<Found>, ApiError> {
    let documents = &services.documents;
    let text = match documents.text(path.to_owned()) {
        Some(open) => open.text,
        None => documents.read(path.to_owned()).await?,
    };
    let language = documents.language_of(path.to_owned());
    let structure = Structure::of(reads_as(path, &language), &text);
    let lines = Lines::new(&text);
    let named = specifiers(path, &structure, &text);
    let names: Vec<(&str, Called)> = named
        .iter()
        .map(|it| (&text[it.range.clone()], it.called))
        .collect();
    let mut found = Vec::new();
    for (target, (specifier, (name, called))) in files_named(services, path, &names)
        .into_iter()
        .zip(named.iter().zip(&names))
    {
        let place = lines.range(&text, specifier.range.clone());
        let item = match target {
            Some(target) => file(&target),
            // An address that is no file of the project is a page of the web.
            None if *called != Called::Module => continue,
            None => HierarchyItem {
                name: (*name).to_owned(),
                kind: SymbolKind::Module,
                detail: Some(match name.starts_with('.') {
                    true => t!("editor.code_view.hierarchy.not_found").into_owned(),
                    false => t!("editor.code_view.hierarchy.package").into_owned(),
                }),
                location: Location {
                    path: path.to_owned(),
                    range: place,
                },
                data: String::new(),
            },
        };
        add(&mut found, item, place);
    }
    Ok(found)
}

/// The files that import a file, by their names, with the places where they do.
pub(super) async fn importers(services: &Services, path: &str) -> Result<Vec<Found>, ApiError> {
    let mut found = Vec::new();
    for place in services.usages_of_a_file(path, false, false).await? {
        add(&mut found, file(&place.path), place.range);
    }
    Ok(found)
}
