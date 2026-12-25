//! The directories of the project (NV-63, N34): a query with `/` at its end, such as `cart/` or `src/cart/`, finds the
//! ones with this name or with this end of the path. Choosing one selects it in the tree of the project.

use std::collections::HashSet;

use webcyclone_plugin_api::{
    Host,
    commands::Argument,
    errors::ApiError,
    icons::Icon,
    search::{CommandTarget, SearchQuery, SearchTarget},
};

use crate::{files::Files, fuzzy::Matcher, names::NameQuery};

/// The command of the tree of the project that selects a node, and its parameter.
const SELECT: &str = "project-tree.select-path";
const PATH: &str = "path";

/// At most this many results are added at once (`search.add`).
const AT_ONCE: usize = 1000;

/// What the person types about a directory; `None` when it is about a file.
pub(crate) fn wanted(text: &str) -> Option<NameQuery> {
    let name = text.trim().strip_suffix('/')?;
    let query = NameQuery::parse(name);
    // `main.ts:12/` is nothing of the kind.
    (!query.is_empty() && !query.has_position()).then_some(query)
}

/// Adds the directories that match, the best first; while the list of files is built, the ones that come too.
pub(crate) async fn search(
    files: &Files,
    host: &Host,
    query: SearchQuery,
    wanted: NameQuery,
) -> Result<(), ApiError> {
    let limit = (query.limit as usize).clamp(1, AT_ONCE);
    let mut matcher = Matcher::default();
    let mut added: HashSet<Box<str>> = HashSet::new();
    loop {
        let known = files.directories();
        let mut found: Vec<(i32, Box<str>)> = Vec::new();
        for path in known.paths {
            // The root has no name: no query fits it.
            if !added.contains(&path)
                && let Some(rank) = wanted.rank(&mut matcher, &path)
            {
                found.push((rank, path));
            }
        }
        sort(&mut found);
        found.truncate(limit);
        let results = found.iter().map(|(rank, path)| {
            let mut result = wanted.result(&mut matcher, path, *rank);
            result.icon = Some(Icon::Directory);
            result.target = SearchTarget::Command(CommandTarget {
                command: SELECT.into(),
                arguments: vec![Argument::new(PATH, path.to_string())],
            });
            result
        });
        if !host.search.add(query.run, results.collect())? || known.complete {
            return Ok(());
        }
        added.extend(found.into_iter().map(|(_, path)| path));
        files.changed(known.generation).await;
    }
}

/// The best first, of equal ones by their paths.
fn sort(found: &mut [(i32, Box<str>)]) {
    found.sort_unstable_by(|(rank, path), (other_rank, other)| {
        other_rank.cmp(rank).then_with(|| path.cmp(other))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N34, NV-63: only a query with `/` at its end is about a directory.
    #[test]
    fn n34_nv63_a_query_with_a_slash_at_its_end_is_about_a_directory() {
        for query in ["cart/", " src/cart/ "] {
            assert!(wanted(query).is_some(), "{query}");
        }
        for query in ["cart", "src/cart", "/", " / ", "main.ts:12/", ""] {
            assert!(wanted(query).is_none(), "{query}");
        }
    }

    /// N34, NV-63: the name first, then its start; with a path the end of the path counts.
    #[test]
    fn n34_nv63_the_directory_with_this_name_comes_first() {
        let order = |query: &str, paths: &[&str]| -> Vec<String> {
            let wanted = wanted(query).expect("a directory");
            let mut matcher = Matcher::default();
            let ranked = paths
                .iter()
                .filter_map(|path| Some((wanted.rank(&mut matcher, path)?, Box::from(*path))));
            let mut ranked: Vec<(i32, Box<str>)> = ranked.collect();
            sort(&mut ranked);
            ranked.into_iter().map(|(_, path)| path.into()).collect()
        };
        let paths = ["", "src/cart-items", "lib/shop/cart", "src/cart", "src/art"];
        assert_eq!(
            order("cart/", &paths),
            ["src/cart", "lib/shop/cart", "src/cart-items"]
        );
        assert_eq!(order("cart/", &["b/cart", "a/cart"]), ["a/cart", "b/cart"]);
        assert_eq!(order("shop/cart/", &paths), ["lib/shop/cart"]);
    }
}
