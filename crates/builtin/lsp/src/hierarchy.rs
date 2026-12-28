//! The trees of calls and of types (docs/decisions/0194). A server that has them is asked for each level. TypeScript 7.0.2
//! has the calls and not the types (docs/decisions/0039): what is above and below a type is found as the marks of
//! inheritance find it (`marks.rs`), only what is directly there.

use std::collections::HashSet;

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    code_insight::{CallDirection, Hierarchy, HierarchyCall, HierarchyItem, TypeDirection},
    errors::ApiError,
    languages::{Location, Place},
    text::Position,
};

use crate::{
    Lsp, State,
    conversation::{position, range},
    marks::Found,
    navigation::symbol_kind,
    sync,
};

/// An item of the server; it gets the item back as it is.
fn item(item: &Value, state: &State) -> Option<HierarchyItem> {
    let detail = item["detail"].as_str().filter(|detail| !detail.is_empty());
    Some(HierarchyItem {
        name: item["name"].as_str()?.to_owned(),
        kind: symbol_kind(item["kind"].as_u64().unwrap_or(0)),
        detail: detail.map(str::to_owned),
        location: Location {
            path: state.api_path(item["uri"].as_str()?)?,
            range: range(&item["selectionRange"])?,
        },
        data: item.to_string(),
    })
}

/// The items of an answer.
fn items(answer: &Value, state: &State) -> Vec<HierarchyItem> {
    let found = answer.as_array().map(Vec::as_slice).unwrap_or_default();
    found
        .iter()
        .filter_map(|found| item(found, state))
        .collect()
}

/// A type that the client found itself: its data is the place of its name.
fn item_of(found: &Found) -> HierarchyItem {
    let (name, kind, path, selection) = found.named();
    HierarchyItem {
        name: name.to_owned(),
        kind: symbol_kind(kind),
        detail: None,
        location: Location {
            path: path.to_owned(),
            range: selection,
        },
        data: json!({"path": path, "name": sync::position(selection.start)}).to_string(),
    }
}

impl Lsp {
    pub(crate) fn data(&self, data: &str) -> Result<Value, ApiError> {
        serde_json::from_str(data).map_err(|_| self.unexpected("hierarchy data"))
    }

    /// The client that gave an item: the file is in its data.
    pub(crate) async fn server_of_data(&self, data: &str) -> &Self {
        let item = self.data(data).unwrap_or_default();
        let of_the_server = item["uri"]
            .as_str()
            .and_then(|uri| self.state().api_path(uri));
        let path = item["path"].as_str().map(str::to_owned).or(of_the_server);
        match path {
            Some(path) => self.server_of(&path).await,
            None => self,
        }
    }

    /// What a tree starts with.
    pub(crate) async fn hierarchy_at(
        &self,
        place: Place,
        hierarchy: Hierarchy,
    ) -> Result<Vec<HierarchyItem>, ApiError> {
        // A person asked and waits for a server that is starting.
        self.server(true).await?;
        let (method, capability) = match hierarchy {
            Hierarchy::Calls => ("textDocument/prepareCallHierarchy", "callHierarchyProvider"),
            Hierarchy::Types if self.described().is_none() => return self.types_at(place).await,
            Hierarchy::Types => ("textDocument/prepareTypeHierarchy", "typeHierarchyProvider"),
        };
        if !self.can(capability) {
            return Ok(Vec::new());
        }
        let answer = self.ask_at(&place, method).await?;
        Ok(items(&answer, &self.state()))
    }

    pub(crate) async fn ask_at(&self, place: &Place, method: &str) -> Result<Value, ApiError> {
        let Place { document, position } = place;
        let path = document.path.clone();
        self.ask(Some(document), method, |state| {
            json!({"textDocument": {"uri": state.uri(&path)}, "position": sync::position(*position)})
        })
        .await
    }

    /// The calls of a function in the whole project, with the places of each.
    pub(crate) async fn calls_of(
        &self,
        data: &str,
        direction: CallDirection,
    ) -> Result<Vec<HierarchyCall>, ApiError> {
        let asked = self.data(data)?;
        let _held = self.load_projects().await?;
        let (method, end) = match direction {
            CallDirection::Incoming => ("callHierarchy/incomingCalls", "from"),
            CallDirection::Outgoing => ("callHierarchy/outgoingCalls", "to"),
        };
        let answer = self.ask(None, method, |_| json!({"item": asked})).await?;
        let state = self.state();
        let found = answer.as_array().map(Vec::as_slice).unwrap_or_default();
        let calls = found.iter().filter_map(|call| {
            let places = call["fromRanges"].as_array().map(Vec::as_slice);
            Some(HierarchyCall {
                item: item(&call[end], &state)?,
                places: places
                    .unwrap_or_default()
                    .iter()
                    .filter_map(range)
                    .collect(),
            })
        });
        Ok(calls.collect())
    }

    /// What is directly above or below a type in the whole project.
    pub(crate) async fn types_of(
        &self,
        data: &str,
        direction: TypeDirection,
    ) -> Result<Vec<HierarchyItem>, ApiError> {
        let asked = self.data(data)?;
        let _held = self.load_projects().await?;
        if self.described().is_none() {
            let path = asked["path"].as_str().zip(position(&asked["name"]));
            let (path, name) = path.ok_or_else(|| self.unexpected("hierarchy data"))?;
            return self.found_types(path.to_owned(), name, direction).await;
        }
        let method = match direction {
            TypeDirection::Supertypes => "typeHierarchy/supertypes",
            TypeDirection::Subtypes => "typeHierarchy/subtypes",
        };
        let answer = self.ask(None, method, |_| json!({"item": asked})).await?;
        Ok(items(&answer, &self.state()))
    }

    /// The type whose name is at a place, declared there or used.
    async fn types_at(&self, place: Place) -> Result<Vec<HierarchyItem>, ApiError> {
        let answer = self.ask_at(&place, "textDocument/definition").await?;
        let asked = self.asked(Some(&place.document))?;
        let mut found: Vec<Found> = Vec::new();
        for (path, at) in self.places(&answer) {
            let one = self.type_at(&asked, path, at).await?;
            found.extend(one.filter(|one| !found.iter().any(|known| known.is_same(one))));
        }
        Ok(found.iter().map(item_of).collect())
    }

    async fn found_types(
        &self,
        path: String,
        name: Position,
        direction: TypeDirection,
    ) -> Result<Vec<HierarchyItem>, ApiError> {
        let asked = self.asked(None)?;
        // None: the file was edited since.
        let Some(of) = self.type_at(&asked, path, name).await? else {
            return Ok(Vec::new());
        };
        let found = match direction {
            TypeDirection::Supertypes => self.bases(&asked, &of, &mut HashSet::new()).await?,
            TypeDirection::Subtypes => {
                let mut direct = Vec::new();
                for below in self.below(&asked, &of).await?.iter() {
                    let bases = self.bases(&asked, below, &mut HashSet::new()).await?;
                    if bases.iter().any(|base| base.is_same(&of)) {
                        direct.push(below.clone());
                    }
                }
                direct
            }
        };
        Ok(found.iter().map(item_of).collect())
    }
}
