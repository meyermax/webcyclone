//! The routes that are known, by their files, and the rows of the tool window (R29).

use std::collections::{BTreeMap, BTreeSet};

use rust_i18n::t;
use webcyclone_core::{
    api::{
        icons::Icon,
        languages::{Location, SymbolKind},
        text::Range,
        tool_windows::TreeNode,
    },
    routes::{Endpoint, FileRoutes, Framework, endpoints},
};

/// So many files that changed at once are the whole project.
const MANY: usize = 200;
/// The row above the others.
pub const SUMMARY: &str = "summary";

/// What is to be looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    All,
    Files(BTreeSet<String>),
}

#[derive(Debug, Default)]
pub struct Index {
    files: BTreeMap<String, FileRoutes>,
    /// The routes of all of them with their whole paths: made when they are asked for after a change.
    whole: Option<Vec<Endpoint>>,
    stale: Option<Wanted>,
    /// Somebody saw the window: from then on it follows the files.
    was_asked: bool,
    is_looking: bool,
    /// All files were looked at.
    is_whole: bool,
    pub filter: Option<Framework>,
}

impl Index {
    /// The window is seen. The first time everything is to be looked at.
    pub fn asked(&mut self) {
        if !self.was_asked {
            self.was_asked = true;
            self.stale = Some(Wanted::All);
        }
    }

    /// A file or a directory changed.
    pub fn changed(&mut self, path: &str) {
        match &mut self.stale {
            _ if !self.was_asked => {}
            Some(Wanted::All) => {}
            Some(Wanted::Files(files)) => {
                files.insert(path.to_owned());
                if files.len() > MANY {
                    self.stale = Some(Wanted::All);
                }
            }
            None => self.stale = Some(Wanted::Files([path.to_owned()].into())),
        }
    }

    pub fn all_changed(&mut self) {
        if self.was_asked {
            self.stale = Some(Wanted::All);
        }
    }

    /// Whether a thread is to begin to look at what changed.
    pub fn begins(&mut self) -> bool {
        let begins = !self.is_looking && self.stale.is_some();
        self.is_looking |= begins;
        begins
    }

    /// What the thread looks at next; `None`: it is done.
    pub fn take_wanted(&mut self) -> Option<Wanted> {
        let next = self.stale.take();
        self.is_looking = next.is_some();
        next
    }

    pub fn knows(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    /// What a file says of routes. Whether it is something else than before.
    pub fn put(&mut self, path: &str, routes: FileRoutes) -> bool {
        let differs = match routes.is_empty() {
            true => self.files.remove(path).is_some(),
            false => {
                let before = self.files.insert(path.to_owned(), routes);
                before.as_ref() != self.files.get(path)
            }
        };
        if differs {
            self.whole = None;
        }
        differs
    }

    /// A file or a directory is gone. Whether it had routes.
    pub fn gone(&mut self, path: &str) -> bool {
        let before = self.files.len();
        let inside = format!("{path}/");
        self.files
            .retain(|file, _| file != path && !file.starts_with(&inside));
        let had = self.files.len() != before;
        if had {
            self.whole = None;
        }
        had
    }

    /// All files were looked at: only these ones may have routes.
    pub fn is_whole_with(&mut self, files: &BTreeSet<String>) {
        self.files.retain(|path, _| files.contains(path));
        self.whole = None;
        self.is_whole = true;
    }

    fn all(&mut self) -> &[Endpoint] {
        let files = &self.files;
        self.whole.get_or_insert_with(|| endpoints(files))
    }

    /// The servers that the project has, for the filter.
    pub fn frameworks(&mut self) -> Vec<Framework> {
        let all: BTreeSet<Framework> = self.all().iter().map(|it| it.framework).collect();
        all.into_iter().collect()
    }

    /// The rows of the first level, or of a group.
    pub fn nodes(&mut self, parent: Option<&str>) -> Vec<TreeNode> {
        let filter = self.filter;
        let is_whole = self.is_whole;
        let shown = self.all().iter();
        let shown: Vec<&Endpoint> = shown
            .filter(|it| filter.is_none_or(|filter| it.framework == filter))
            .collect();
        if let Some(parent) = parent {
            let mut seen: BTreeMap<String, usize> = BTreeMap::new();
            let inside = shown.iter().filter(|it| group_of(it) == parent);
            return inside.map(|it| row(it, &mut seen)).collect();
        }
        let files: BTreeSet<&str> = shown.iter().map(|it| it.file.as_str()).collect();
        let summary = match (shown.len(), files.len()) {
            (0, _) if !is_whole => t!("editor.endpoints.looking"),
            (0, _) => t!("editor.endpoints.nothing"),
            (1, _) => t!("editor.endpoints.found_one"),
            (count, 1) => t!("editor.endpoints.found_in_one", count = count),
            (count, files) => t!("editor.endpoints.found", count = count, files = files),
        };
        let mut nodes = vec![TreeNode::new(SUMMARY, summary.into_owned())];
        let mut groups = BTreeSet::new();
        for endpoint in shown {
            let id = group_of(endpoint);
            if groups.insert(id.clone()) {
                nodes.push(group(id, endpoint));
            }
        }
        nodes
    }

    /// The route of a row.
    pub fn endpoint(&mut self, id: &str) -> Option<Endpoint> {
        let (group, _) = id.strip_prefix(ROUTE)?.rsplit_once('\n')?;
        let group = group.to_owned();
        let mut seen = BTreeMap::new();
        let all = self.all().iter().filter(|it| group_of(it) == group);
        let mut all = all.map(|it| (id_of(it, &mut seen), it));
        all.find(|(own, _)| own == id).map(|(_, it)| it.clone())
    }

    /// Where a row goes: the code of its route, or the first one of the group.
    pub fn place_of(&mut self, id: &str) -> Option<Location> {
        let found = match self.endpoint(id) {
            Some(endpoint) => endpoint,
            None => self.all().iter().find(|it| group_of(it) == id)?.clone(),
        };
        Some(Location {
            path: found.file,
            range: Range::at(found.at),
        })
    }
}

/// Before the ids of the rows of the routes.
const ROUTE: &str = "route\n";

/// The routes of a class, or of a file, are together. No path has a line break in it.
fn group_of(endpoint: &Endpoint) -> String {
    let owner = match endpoint.framework {
        Framework::NestJs => endpoint.owner.as_deref().unwrap_or_default(),
        _ => "",
    };
    format!("{}\t{owner}", endpoint.file)
}

/// The id says what the route is and not where it stands in the list: the selection stays when others come.
fn id_of(endpoint: &Endpoint, seen: &mut BTreeMap<String, usize>) -> String {
    let route = format!("{} {}", endpoint.method, endpoint.path);
    let number = seen.entry(route.clone()).or_default();
    *number += 1;
    let again = match *number {
        1 => String::new(),
        number => format!(" {number}"),
    };
    format!("{ROUTE}{}\n{route}{again}", group_of(endpoint))
}

fn group(id: String, endpoint: &Endpoint) -> TreeNode {
    let name = endpoint.file.rsplit('/').next().unwrap_or(&endpoint.file);
    let (label, icon) = match (&endpoint.owner, endpoint.framework) {
        (Some(owner), Framework::NestJs) => (owner.clone(), Icon::Symbol(SymbolKind::Class)),
        _ => (name.to_owned(), Icon::File(name.to_owned())),
    };
    TreeNode {
        detail: Some(format!("{} · {}", endpoint.framework.name(), endpoint.file)),
        icon: Some(icon),
        expandable: true,
        expanded: true,
        ..TreeNode::new(id, label)
    }
}

fn row(endpoint: &Endpoint, seen: &mut BTreeMap<String, usize>) -> TreeNode {
    TreeNode {
        detail: endpoint.handler.clone(),
        icon: Some(Icon::Symbol(SymbolKind::Method)),
        ..TreeNode::new(
            id_of(endpoint, seen),
            format!("{} {}", endpoint.method, endpoint.path),
        )
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::{api::texts::Label, routes::of_file};

    use super::*;

    const USERS: &str = "\
@Controller('users')
export class UsersController {
  @Get() list() {}
  @Get(':id') find() {}
}
";
    const PETS: &str =
        "import { Router } from 'express';\nconst pets = Router();\npets.get('/pets', all);\n";

    fn index() -> Index {
        let mut index = Index::default();
        for (path, text) in [("src/users.ts", USERS), ("src/pets.ts", PETS)] {
            assert!(index.put(path, of_file(path, text)));
        }
        index
    }

    fn rows(nodes: &[TreeNode]) -> Vec<String> {
        let nodes = nodes.iter().map(|node| {
            let Label::Data(label) = &node.label else {
                panic!("a text of the resources");
            };
            format!("{label} | {}", node.detail.as_deref().unwrap_or_default())
        });
        nodes.collect()
    }

    /// R29, RN-106: the routes are under their class or their file; a row goes to the code of its route, and the filter
    /// leaves one server.
    #[test]
    fn r29_rn106_the_rows() {
        let mut index = index();
        let top = index.nodes(None);
        let expected = [
            "Found 3 endpoints in 2 files | ",
            "pets.ts | Express · src/pets.ts",
            "UsersController | NestJS · src/users.ts",
        ];
        assert_eq!(rows(&top), expected);
        let users = index.nodes(Some(&top[2].id));
        assert_eq!(rows(&users), ["GET /users | list", "GET /users/:id | find"]);
        let place = |index: &mut Index, id: &str| {
            let place = index.place_of(id).unwrap();
            (place.path, place.range.start.line)
        };
        assert_eq!(place(&mut index, &users[1].id), ("src/users.ts".into(), 3));
        assert_eq!(place(&mut index, &top[1].id), ("src/pets.ts".into(), 2));
        assert_eq!(index.place_of(SUMMARY), None);
        assert_eq!(index.frameworks(), [Framework::NestJs, Framework::Express]);
        index.filter = Some(Framework::Express);
        assert_eq!(index.nodes(None).len(), 2);
    }

    /// R29: a route keeps the id of its row when another one comes before it, and two that are the same have two.
    #[test]
    fn r29_the_ids_of_the_rows() {
        let mut index = index();
        let id = |index: &mut Index, at: usize| {
            let top = index.nodes(None);
            index.nodes(Some(&top[2].id))[at].id.clone()
        };
        let before = id(&mut index, 1);
        let more = USERS.replace(
            "  @Get() list",
            "  @Post() add() {}\n  @Get(':id') again() {}\n  @Get() list",
        );
        assert!(index.put("src/users.ts", of_file("src/users.ts", &more)));
        assert_eq!(id(&mut index, 1), before);
        assert_ne!(id(&mut index, 3), before);
        assert_eq!(
            index.endpoint(&before).unwrap().handler.as_deref(),
            Some("again")
        );
    }

    /// R29: nothing is looked at before the window is seen; then everything once, and what changes.
    #[test]
    fn r29_what_is_looked_at() {
        let mut index = index();
        index.changed("a.ts");
        assert!(!index.begins());
        index.asked();
        assert!(index.begins() && !index.begins(), "one thread");
        assert_eq!(index.take_wanted(), Some(Wanted::All));
        index.changed("a.ts");
        index.changed("b.ts");
        let files = ["a.ts", "b.ts"].map(str::to_owned);
        assert_eq!(index.take_wanted(), Some(Wanted::Files(files.into())));
        assert_eq!(index.take_wanted(), None);
        assert!(
            !index.put("src/pets.ts", of_file("src/pets.ts", PETS)),
            "the same"
        );
        assert!(index.put("src/pets.ts", of_file("src/pets.ts", "")));
        assert!(index.gone("src") && !index.gone("src"));
        assert!(index.nodes(None).len() == 1);
    }
}
