//! The files of the project a refactoring looks into (N17): the ones where the search for text finds what they would
//! say, so that the rules of `.gitignore` hold and the text of an open document counts. Without a search — the plugin
//! that has it is turned off — the directories are read here.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use regex::Regex;
use webcyclone_core::{
    ProjectPaths, SearchResults, SearchUpdate,
    api::{
        documents::Documents as _,
        errors::ApiError,
        search::{SearchKind, SearchOptions, SearchTarget},
    },
    documents::DocumentService,
};

use crate::editor::kinds::foreign::is_foreign;

/// The files that name other ones: scripts, components, styles, pages, configurations, the pages of Markdown.
pub const CODE: [&str; 17] = [
    "*.ts", "*.tsx", "*.mts", "*.cts", "*.js", "*.jsx", "*.mjs", "*.cjs", "*.vue", "*.svelte",
    "*.astro", "*.css", "*.scss", "*.html", "*.htm", "*.json", "*.md",
];

/// More lines than this are not asked of the search: a line is one result.
const MOST_LINES: u32 = 1_000_000;
/// Directories that are not the person's, when no `.gitignore` is read.
const NOT_READ: [&str; 4] = ["node_modules", "target", "dist", "build"];

pub struct Candidates<'a> {
    pub search: &'a SearchResults,
    pub documents: &'a DocumentService,
    pub paths: &'a ProjectPaths,
}

impl Candidates<'_> {
    /// The files that have a line with the regular expression, in a directory or everywhere; `masks`: of these names
    /// only, none for every text. Files of libraries are never among them.
    pub async fn with(
        &self,
        expression: &str,
        masks: &[&str],
        directory: Option<&str>,
    ) -> Result<BTreeSet<String>, ApiError> {
        let options = SearchOptions {
            directory: directory.map(str::to_owned),
            match_case: true,
            whole_word: false,
            regular_expression: true,
            files: masks.iter().map(|mask| (*mask).to_owned()).collect(),
        };
        let mut run = self
            .search
            .start(SearchKind::Text, expression, MOST_LINES, &options)?;
        let mut found = BTreeSet::new();
        let mut has_searched = false;
        while let Some(update) = run.next().await {
            match update {
                SearchUpdate::Results { results, .. } => {
                    has_searched = true;
                    found.extend(
                        results
                            .into_iter()
                            .filter_map(|result| match result.target {
                                SearchTarget::Location(place) => Some(place.path),
                                SearchTarget::File(path) => Some(path),
                                SearchTarget::Command(_) => None,
                            }),
                    );
                }
                SearchUpdate::Ended { result, .. } => {
                    result?;
                    has_searched = true;
                }
            }
        }
        if !has_searched {
            found = self.read(expression, masks, directory).await;
        }
        found.retain(|name| !is_foreign(name));
        Ok(found)
    }

    /// The same without a search.
    async fn read(
        &self,
        expression: &str,
        masks: &[&str],
        directory: Option<&str>,
    ) -> BTreeSet<String> {
        let Ok(expression) = Regex::new(&format!("(?m){expression}")) else {
            return BTreeSet::new();
        };
        let ends: Vec<&str> = masks
            .iter()
            .map(|mask| mask.trim_start_matches('*'))
            .collect();
        let mut found = BTreeSet::new();
        for name in files_in(self.paths.root(), directory.unwrap_or_default()) {
            if !ends.is_empty() && !ends.iter().any(|end| name.ends_with(end)) {
                continue;
            }
            let text = self.documents.read(name.clone()).await;
            if text.is_ok_and(|text| expression.is_match(&text)) {
                found.insert(name);
            }
        }
        found
    }
}

/// The files below a directory of the project, by their names from its root.
pub fn files_in(root: &Path, directory: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut waiting: Vec<PathBuf> = vec![root.join(directory)];
    while let Some(directory) = waiting.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_dir() && !name.starts_with('.') && !NOT_READ.contains(&&*name) {
                waiting.push(entry.path());
            } else if kind.is_file()
                && let Ok(name) = entry.path().strip_prefix(root)
            {
                found.push(name.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}
