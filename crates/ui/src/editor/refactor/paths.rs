//! How another file is named after a file or a directory moved (N17, docs/decisions/0187): the rules by which TypeScript
//! finds a module — the ends that are left out, the end of the compiled file, `index`, `paths` and `baseUrl` of the
//! nearest `tsconfig.json` — and the way back, in the manner the name was written before. Every path is a name from the
//! root of the project, with `/`.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use super::{json::Json, specifiers::Called};
use crate::editor::files::tabs::{is_in, moved_name};

/// What is asked of the files of the project.
pub trait Files {
    fn is_file(&self, name: &str) -> bool;
    /// The text of a file, the one in the editor when it is open.
    fn text(&self, name: &str) -> Option<String>;
}

/// A file or a directory that is somewhere else or has another name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub from: String,
    pub to: String,
    pub is_directory: bool,
}

impl Move {
    /// The name of a file after it.
    pub fn after(&self, name: &str) -> String {
        moved_name(name, &self.from, &self.to).unwrap_or_else(|| name.to_owned())
    }

    fn has(&self, name: &str) -> bool {
        is_in(name, &self.from)
    }
}

/// The files as they are after the move, before it is made.
struct After<'a> {
    files: &'a dyn Files,
    change: &'a Move,
}

impl After<'_> {
    fn before(&self, name: &str) -> Option<String> {
        match moved_name(name, &self.change.to, &self.change.from) {
            Some(before) => Some(before),
            None => (!self.change.has(name)).then(|| name.to_owned()),
        }
    }
}

impl Files for After<'_> {
    fn is_file(&self, name: &str) -> bool {
        self.before(name)
            .is_some_and(|name| self.files.is_file(&name))
    }

    fn text(&self, name: &str) -> Option<String> {
        self.files.text(&self.before(name)?)
    }
}

pub fn directory(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(directory, _)| directory)
}

pub fn last(name: &str) -> &str {
    name.rsplit_once('/').map_or(name, |(_, last)| last)
}

fn join(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        directory => format!("{directory}/{name}"),
    }
}

/// What `path` is from a directory; `None`: it leads out of the project.
pub fn from_directory(directory: &str, path: &str) -> Option<String> {
    let mut names: Vec<&str> = directory
        .split('/')
        .filter(|name| !name.is_empty())
        .collect();
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." => {
                names.pop()?;
            }
            name => names.push(name),
        }
    }
    Some(names.join("/"))
}

/// The path from a directory to a file, as an import has it: with `./` or `../`.
pub fn relative(directory: &str, to: &str) -> String {
    let from: Vec<&str> = directory
        .split('/')
        .filter(|name| !name.is_empty())
        .collect();
    let to: Vec<&str> = to.split('/').filter(|name| !name.is_empty()).collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut names = vec![".."; from.len() - common];
    if names.is_empty() {
        names.push(".");
    }
    names.extend(&to[common..]);
    names.join("/")
}

/// The ends of the files of a module that an import may leave out, in the order they are looked for.
const LEFT_OUT: [&str; 12] = [
    ".ts", ".tsx", ".d.ts", ".js", ".jsx", ".json", ".mts", ".cts", ".mjs", ".cjs", ".vue",
    ".svelte",
];
/// The ones that may be left out whatever stood there before.
const ALWAYS_LEFT_OUT: [&str; 5] = [".d.ts", ".ts", ".tsx", ".js", ".jsx"];
/// The ends of the compiled files, and of the files they are compiled from.
const COMPILED: [(&str, &[&str]); 4] = [
    (".js", &[".ts", ".tsx", ".d.ts"]),
    (".jsx", &[".tsx", ".d.ts"]),
    (".mjs", &[".mts", ".d.mts"]),
    (".cjs", &[".cts", ".d.cts"]),
];

/// The end of a name that has one of `ends`, the longest.
fn end_among<'a>(name: &str, ends: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let ends = ends.into_iter().filter(|end| name.ends_with(end));
    ends.max_by_key(|end| end.len())
}

/// How the name of a module says which file it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spelled {
    Whole,
    /// With the end of the compiled file.
    Compiled,
    WithoutEnd,
    /// A directory, whose `index` it is.
    Directory,
}

/// The file a module is, by its path; `only_directory`: the path ended with a `/`.
fn module(files: &dyn Files, path: &str, only_directory: bool) -> Option<(String, Spelled)> {
    if !only_directory && !path.is_empty() {
        for (compiled, sources) in COMPILED {
            let Some(stem) = path.strip_suffix(compiled) else {
                continue;
            };
            let mut sources = sources.iter().map(|end| format!("{stem}{end}"));
            if let Some(source) = sources.find(|name| files.is_file(name)) {
                return Some((source, Spelled::Compiled));
            }
        }
        if files.is_file(path) {
            return Some((path.to_owned(), Spelled::Whole));
        }
        let mut names = LEFT_OUT.iter().map(|end| format!("{path}{end}"));
        if let Some(file) = names.find(|name| files.is_file(name)) {
            return Some((file, Spelled::WithoutEnd));
        }
    }
    let index = join(path, "index");
    let mut names = LEFT_OUT.iter().map(|end| format!("{index}{end}"));
    let file = names.find(|name| files.is_file(name))?;
    Some((file, Spelled::Directory))
}

/// The file a style names, and how.
fn style(files: &dyn Files, path: &str) -> Option<(String, Spelled)> {
    let hidden = join(directory(path), &format!("_{}", last(path)));
    let whole = [path, &hidden];
    if let Some(name) = whole.into_iter().find(|name| files.is_file(name)) {
        return Some((name.to_owned(), Spelled::Whole));
    }
    let ends = [".scss", ".sass", ".css"];
    let mut names = whole
        .into_iter()
        .flat_map(|name| ends.map(|end| format!("{name}{end}")));
    if let Some(name) = names.find(|name| files.is_file(name)) {
        return Some((name, Spelled::WithoutEnd));
    }
    let index = [join(path, "_index.scss"), join(path, "index.scss")];
    let name = index.into_iter().find(|name| files.is_file(name))?;
    Some((name, Spelled::Directory))
}

/// The aliases of the modules: `paths` and `baseUrl` of a `tsconfig.json`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Aliases {
    base: Option<String>,
    /// A pattern with one `*` or none, and the paths it stands for.
    paths: Vec<(String, Vec<String>)>,
}

/// Configurations that extend each other further than this are a mistake.
const MOST_EXTENDED: usize = 8;

impl Aliases {
    /// The ones that hold for the files of a directory.
    fn around(files: &dyn Files, of: &str) -> Self {
        let mut of = of;
        loop {
            for name in ["tsconfig.json", "jsconfig.json"] {
                let config = join(of, name);
                if let Some(aliases) = Self::read(files, &config, MOST_EXTENDED) {
                    return aliases;
                }
            }
            if of.is_empty() {
                return Self::default();
            }
            of = directory(of);
        }
    }

    fn read(files: &dyn Files, config: &str, deeper: usize) -> Option<Self> {
        let json = Json::read(&files.text(config)?)?;
        let options = json.get("compilerOptions");
        let own = directory(config);
        let base = options.and_then(|options| options.get("baseUrl")?.text());
        let base = base.and_then(|base| from_directory(own, base));
        let paths = options.and_then(|options| options.get("paths"));
        let mut aliases = Self {
            base: base.clone(),
            paths: Vec::new(),
        };
        if let Some(Json::Object(paths)) = paths {
            let from = base.as_deref().unwrap_or(own);
            let targets = |targets: &Json| {
                let targets = targets.texts().into_iter();
                targets
                    .filter_map(|target| from_directory(from, target))
                    .collect()
            };
            let paths = paths.iter();
            aliases.paths = paths
                .map(|(pattern, of)| (pattern.clone(), targets(of)))
                .collect();
        }
        if deeper == 0 || !aliases.paths.is_empty() {
            return Some(aliases);
        }
        // What it extends, the last one first; then the configurations a configuration without files refers to.
        let extended = json.get("extends").map(Json::texts).unwrap_or_default();
        let extended = extended
            .into_iter()
            .rev()
            .filter(|name| name.starts_with('.'));
        let referred = match json.get("references") {
            Some(Json::List(list)) => list
                .iter()
                .filter_map(|of| of.get("path")?.text())
                .collect(),
            _ => Vec::new(),
        };
        for name in extended.chain(referred) {
            let Some(path) = from_directory(own, name) else {
                continue;
            };
            let names = [format!("{path}.json"), join(&path, "tsconfig.json"), path];
            let read = names
                .iter()
                .filter(|name| name.ends_with(".json"))
                .find_map(|name| Self::read(files, name, deeper - 1));
            let Some(read) = read else {
                continue;
            };
            aliases.base = aliases.base.or(read.base);
            if !read.paths.is_empty() {
                aliases.paths = read.paths;
                break;
            }
        }
        Some(aliases)
    }

    /// The same after the move: the configuration is changed with the imports.
    fn after(mut self, change: &Move) -> Self {
        self.base = self.base.map(|base| change.after(&base));
        for target in self.paths.iter_mut().flat_map(|(_, targets)| targets) {
            *target = change.after(target);
        }
        self
    }

    /// The paths a name may stand for, in the order they are looked at.
    fn paths_of(&self, name: &str) -> Vec<String> {
        let matching = self.paths.iter().filter_map(|(pattern, targets)| {
            let (star, length) = match pattern.split_once('*') {
                None => (name == pattern).then_some(("", usize::MAX))?,
                Some((before, after)) => {
                    let star = name.strip_prefix(before)?.strip_suffix(after)?;
                    (star, before.len())
                }
            };
            Some((star, length, targets))
        });
        let best = matching.max_by_key(|(_, length, _)| *length);
        let mut paths: Vec<String> = best.map_or_else(Vec::new, |(star, _, targets)| {
            let targets = targets.iter().map(|target| target.replacen('*', star, 1));
            targets.collect()
        });
        if let Some(base) = &self.base {
            paths.extend(from_directory(base, name));
        }
        paths
    }

    /// The name of a path; the alias `was` had is tried first.
    fn name_of(&self, path: &str, was: &str) -> Option<String> {
        let is_of = |pattern: &str| {
            let (before, after) = pattern.split_once('*').unwrap_or((pattern, ""));
            was.starts_with(before) && was.ends_with(after)
        };
        let named = |(pattern, targets): &(String, Vec<String>)| {
            targets
                .iter()
                .find_map(|target| match target.split_once('*') {
                    None => (target == path).then(|| pattern.clone()),
                    Some((before, after)) => {
                        let star = path.strip_prefix(before)?.strip_suffix(after)?;
                        (!star.is_empty()).then(|| pattern.replacen('*', star, 1))
                    }
                })
        };
        let (like, others): (Vec<_>, Vec<_>) =
            self.paths.iter().partition(|(pattern, _)| is_of(pattern));
        // From `baseUrl`, only for a name that was written so.
        let by_base = like.is_empty();
        let from_base = || {
            let below = match self.base.as_deref()? {
                "" => Some(path),
                base => path.strip_prefix(base)?.strip_prefix('/'),
            };
            below.filter(|_| by_base).map(str::to_owned)
        };
        let of_the_same = like.into_iter().find_map(named);
        of_the_same
            .or_else(from_base)
            .or_else(|| others.into_iter().find_map(named))
    }
}

/// Gives the names that a move makes wrong their new form. Made for one move: it keeps the configurations it read.
pub struct Names<'a> {
    files: &'a dyn Files,
    change: &'a Move,
    before: RefCell<HashMap<String, Rc<Aliases>>>,
    after: RefCell<HashMap<String, Rc<Aliases>>>,
}

impl<'a> Names<'a> {
    pub fn new(files: &'a dyn Files, change: &'a Move) -> Self {
        Self {
            files,
            change,
            before: RefCell::default(),
            after: RefCell::default(),
        }
    }

    fn aliases_before(&self, directory: &str) -> Rc<Aliases> {
        let mut known = self.before.borrow_mut();
        let read = || Rc::new(Aliases::around(self.files, directory));
        known
            .entry(directory.to_owned())
            .or_insert_with(read)
            .clone()
    }

    fn aliases_after(&self, directory: &str) -> Rc<Aliases> {
        let after = After {
            files: self.files,
            change: self.change,
        };
        let read = || Rc::new(Aliases::around(&after, directory).after(self.change));
        let mut known = self.after.borrow_mut();
        known
            .entry(directory.to_owned())
            .or_insert_with(read)
            .clone()
    }

    /// The aliases that stand for the moved file itself: what else names it than its own name.
    pub fn whole_aliases(&self) -> Vec<String> {
        let aliases = self.aliases_before(directory(&self.change.from));
        let paths = aliases.paths.iter().filter(|(pattern, targets)| {
            let is_it = |target: &String| self.moved(target, Called::Module, false).is_some();
            !pattern.contains('*') && targets.iter().any(is_it)
        });
        paths.map(|(pattern, _)| pattern.clone()).collect()
    }

    /// What `name`, written in the file `document` of before the move, has to be after it; `None`: it stays.
    pub fn after(&self, document: &str, name: &str, called: Called) -> Option<String> {
        // `./a.svg?raw`, `./a.html#part`.
        let ends = |letter: char| letter == '?' || letter == '#' && called == Called::Address;
        let (path, rest) = name.split_at(name.find(ends).unwrap_or(name.len()));
        if path.is_empty() || path.contains(':') || path.contains('\\') {
            return None;
        }
        let new = self.path_after(document, path, called)?;
        (new != path).then(|| format!("{new}{rest}"))
    }

    fn path_after(&self, document: &str, path: &str, called: Called) -> Option<String> {
        let (before, after) = (directory(document), self.change.after(document));
        let after = directory(&after);
        let is_relative =
            matches!(path, "." | "..") || path.starts_with("./") || path.starts_with("../");
        let slash = path.ends_with('/');
        if let Some(from_root) = path.strip_prefix('/') {
            let from_root = from_root.trim_end_matches('/');
            let moved =
                (called == Called::Address).then(|| self.moved(from_root, called, slash))??;
            return Some(format!("/{moved}{}", if slash { "/" } else { "" }));
        }
        if called == Called::Module && !is_relative {
            return self.alias_after(path, before, after);
        }
        let target = from_directory(before, path)?;
        let moved = self.moved(&target, called, slash);
        if moved.is_none() {
            // The file it names stays: only a text that moved has another way to it.
            if before == after {
                return None;
            }
            let is_there = match called {
                Called::Module => true,
                Called::Style => style(self.files, &target).is_some(),
                Called::Address | Called::Path => is_relative || self.files.is_file(&target),
            };
            if !is_there {
                return None;
            }
        }
        let new = moved.as_ref().unwrap_or(&target);
        let new = relative(after, new);
        // It may have been written with more than it needs: `./../a`.
        if new == relative(before, &target) {
            return None;
        }
        let new = match is_relative {
            true => new.as_str(),
            false => new.strip_prefix("./").unwrap_or(&new),
        };
        // The `index` of `./lib/` that is a file with another name now.
        let slash = slash && (moved.is_none() || self.change.is_directory);
        Some(format!("{new}{}", if slash { "/" } else { "" }))
    }

    /// A name that is no path from the directory of the text: of a package, or of an alias.
    fn alias_after(&self, name: &str, before: &str, after: &str) -> Option<String> {
        let aliases = self.aliases_before(before);
        let is_there = |path: &String| {
            self.moved(path, Called::Module, false).is_some()
                || before != after && module(self.files, path, false).is_some()
        };
        let target = aliases.paths_of(name).into_iter().find(is_there)?;
        let target = self.moved(&target, Called::Module, false).unwrap_or(target);
        let aliases = self.aliases_after(after);
        if aliases.paths_of(name).contains(&target) {
            return None;
        }
        let named = aliases.name_of(&target, name);
        Some(named.unwrap_or_else(|| relative(after, &target)))
    }

    /// Where what is at `path` is after the move, spelled in the same manner; `None`: it did not move.
    fn moved(&self, path: &str, called: Called, slash: bool) -> Option<String> {
        let Move {
            from,
            to,
            is_directory,
        } = self.change;
        if *is_directory {
            let is_the_file_beside_it = || {
                let found = module(self.files, path, false);
                found.is_some_and(|(_, spelled)| spelled != Spelled::Directory)
            };
            if path == from && called == Called::Module && !slash && is_the_file_beside_it() {
                return None;
            }
            return moved_name(path, from, to);
        }
        if path == from && called != Called::Module {
            return Some(to.clone());
        }
        let (file, spelled) = match called {
            Called::Address | Called::Path => return None,
            Called::Module if may_be(path, from) => module(self.files, path, slash)?,
            Called::Style if may_be(path, from) => style(self.files, path)?,
            _ => return None,
        };
        if file != *from {
            return None;
        }
        Some(match called {
            Called::Style => styled(to, path, spelled),
            _ => spelled_as(to, from, path, spelled),
        })
    }
}

/// The files that names written in the file `document` are; `None`: a package, a page of the web, or nothing that is
/// there.
pub fn files_named(
    files: &dyn Files,
    document: &str,
    names: &[(&str, Called)],
) -> Vec<Option<String>> {
    let own = directory(document);
    let mut aliases = None;
    let mut named = |name: &str, called: Called| {
        let ends = |letter: char| letter == '?' || letter == '#' && called == Called::Address;
        let path = &name[..name.find(ends).unwrap_or(name.len())];
        if path.is_empty() || path.contains([':', '\\']) {
            return None;
        }
        let slash = path.ends_with('/');
        let at = |path: &str| match called {
            Called::Module => module(files, path, slash).map(|(file, _)| file),
            Called::Style => style(files, path).map(|(file, _)| file),
            Called::Address | Called::Path => files.is_file(path).then(|| path.to_owned()),
        };
        if let Some(from_root) = path.strip_prefix('/') {
            return at(from_root).filter(|_| called == Called::Address);
        }
        if called == Called::Module && !path.starts_with('.') {
            let aliases = aliases.get_or_insert_with(|| Aliases::around(files, own));
            let mut paths = aliases.paths_of(path).into_iter();
            return paths.find_map(|path| at(&path));
        }
        at(&from_directory(own, path)?)
    };
    let names = names.iter();
    names.map(|(name, called)| named(name, *called)).collect()
}

/// Whether a path without its end, or of a directory, may be the file at all: asked before the disk is.
fn may_be(path: &str, file: &str) -> bool {
    let stem = |name: &str| {
        let own = last(name).trim_start_matches('_');
        let end = own.find('.').filter(|at| *at > 0).unwrap_or(own.len());
        join(directory(name), &own[..end])
    };
    stem(path) == stem(file) || directory(file) == path
}

/// The new path of a module whose old one was `path`.
fn spelled_as(to: &str, from: &str, path: &str, spelled: Spelled) -> String {
    let compiled = || {
        let ends = COMPILED.iter();
        let found = ends
            .flat_map(|(end, sources)| sources.iter().map(move |source| (*end, *source)))
            .filter(|(end, source)| to.ends_with(source) && (*end != ".jsx" || path.ends_with(end)))
            .max_by_key(|(end, source)| (source.len(), path.ends_with(end)));
        found.map(|(end, source)| format!("{}{end}", to.strip_suffix(source).unwrap_or(to)))
    };
    match spelled {
        Spelled::Whole => to.to_owned(),
        Spelled::Compiled => compiled().unwrap_or_else(|| to.to_owned()),
        Spelled::WithoutEnd | Spelled::Directory => {
            let own = end_among(from, LEFT_OUT).filter(|end| to.ends_with(end));
            let Some(end) = end_among(to, ALWAYS_LEFT_OUT).or(own) else {
                return compiled().unwrap_or_else(|| to.to_owned());
            };
            let stem = to.strip_suffix(end).unwrap_or(to);
            match last(stem) == "index" && last(path) != "index" {
                true => directory(stem).to_owned(),
                false => stem.to_owned(),
            }
        }
    }
}

/// The new path of a style.
fn styled(to: &str, path: &str, spelled: Spelled) -> String {
    let own = last(to);
    let own = match last(path).starts_with('_') {
        true => own,
        false => own.trim_start_matches('_'),
    };
    let end = end_among(own, [".scss", ".sass", ".css"]).filter(|_| spelled != Spelled::Whole);
    let own = end.and_then(|end| own.strip_suffix(end)).unwrap_or(own);
    match own == "index" && spelled == Spelled::Directory {
        true => directory(to).to_owned(),
        false => join(directory(to), own),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// The files of a project with their texts.
    struct Project(BTreeMap<&'static str, &'static str>);

    impl Files for Project {
        fn is_file(&self, name: &str) -> bool {
            self.0.contains_key(name)
        }

        fn text(&self, name: &str) -> Option<String> {
            self.0.get(name).map(|text| (*text).to_owned())
        }
    }

    fn project(files: &[&'static str]) -> Project {
        Project(files.iter().map(|name| (*name, "")).collect())
    }

    fn moved(from: &str, to: &str) -> Move {
        Move {
            from: from.into(),
            to: to.into(),
            is_directory: false,
        }
    }

    fn directory_moved(from: &str, to: &str) -> Move {
        Move {
            is_directory: true,
            ..moved(from, to)
        }
    }

    /// What the names of `document` are after the move: `=` for one that stays.
    fn after(
        project: &Project,
        change: &Move,
        called: Called,
        document: &str,
        names: &[&str],
    ) -> Vec<String> {
        let renamed = Names::new(project, change);
        let names = names.iter();
        names
            .map(|name| {
                let new = renamed.after(document, name, called);
                new.unwrap_or_else(|| "=".into())
            })
            .collect()
    }

    #[test]
    fn n17_paths_are_read_and_written_from_a_directory() {
        assert_eq!(
            from_directory("src/a", "../b/./c").as_deref(),
            Some("src/b/c")
        );
        assert_eq!(from_directory("src", "../..").as_deref(), None);
        assert_eq!(from_directory("src", "..").as_deref(), Some(""));
        assert_eq!(relative("src/a", "src/b/c"), "../b/c");
        assert_eq!(relative("src", "src/b"), "./b");
        assert_eq!(relative("src/a", "src"), "..");
        assert_eq!(relative("src", "src"), ".");
        assert_eq!(relative("", "b"), "./b");
    }

    #[test]
    fn n17_a_renamed_file_is_named_in_the_manner_it_was() {
        let files = project(&["src/a.ts", "src/b.ts", "src/ab.ts", "lib/c.ts"]);
        let change = moved("src/a.ts", "src/deep/new.ts");
        let names = [
            "./a",
            "./a.js",
            "./a.ts",
            "./../src/a",
            "./ab",
            "./b",
            "a",
            "./a?worker",
        ];
        assert_eq!(
            after(&files, &change, Called::Module, "src/b.ts", &names),
            [
                "./deep/new",
                "./deep/new.js",
                "./deep/new.ts",
                "./deep/new",
                "=",
                "=",
                "=",
                "./deep/new?worker"
            ]
        );
        assert_eq!(
            after(&files, &change, Called::Module, "lib/c.ts", &["../src/a"]),
            ["../src/deep/new"]
        );
    }

    #[test]
    fn n17_the_imports_of_the_file_that_moved_lead_where_they_did() {
        let files = project(&["src/a.ts", "src/b.ts", "src/deep/c.ts"]);
        let change = moved("src/a.ts", "src/deep/a.ts");
        let names = ["./b", "./deep/c", ".", "react", "./deep/", "./missing"];
        assert_eq!(
            after(&files, &change, Called::Module, "src/a.ts", &names),
            ["../b", "./c", "..", "=", "./", "../missing"]
        );
    }

    #[test]
    fn n17_the_ends_follow_the_kind_of_the_file() {
        let files = project(&["a.ts", "b.tsx", "c.mts", "d.ts", "x.ts"]);
        let of = |from: &str, to: &str, names: &[&str]| {
            after(&files, &moved(from, to), Called::Module, "x.ts", names)
        };
        assert_eq!(
            of("a.ts", "n.mts", &["./a", "./a.js"]),
            ["./n.mjs", "./n.mjs"]
        );
        assert_eq!(of("a.ts", "n.tsx", &["./a", "./a.js"]), ["./n", "./n.js"]);
        assert_eq!(
            of("b.tsx", "n.tsx", &["./b.jsx", "./b.js"]),
            ["./n.jsx", "./n.js"]
        );
        assert_eq!(of("c.mts", "n.mts", &["./c.mjs"]), ["./n.mjs"]);
        assert_eq!(of("a.ts", "n.d.ts", &["./a", "./a.js"]), ["./n", "./n.js"]);
        assert_eq!(of("a.ts", "n.css", &["./a"]), ["./n.css"]);
    }

    #[test]
    fn n17_an_index_is_its_directory() {
        let files = project(&["src/lib/index.ts", "src/x.ts", "src/lib/y.ts", "src/a.ts"]);
        let change = moved("src/lib/index.ts", "src/lib/main.ts");
        assert_eq!(
            after(
                &files,
                &change,
                Called::Module,
                "src/x.ts",
                &["./lib", "./lib/", "./lib/index"]
            ),
            ["./lib/main", "./lib/main", "./lib/main"]
        );
        assert_eq!(
            after(
                &files,
                &change,
                Called::Module,
                "src/lib/y.ts",
                &[".", "./index.js"]
            ),
            ["./main", "./main.js"]
        );
        let change = moved("src/a.ts", "src/new/index.ts");
        assert_eq!(
            after(
                &files,
                &change,
                Called::Module,
                "src/x.ts",
                &["./a", "./a.js"]
            ),
            ["./new", "./new/index.js"]
        );
    }

    /// `./a` is `a.ts`, not `a.tsx` nor the directory `a`.
    #[test]
    fn n17_only_the_file_that_the_name_means_counts() {
        let files = project(&["a.ts", "a.tsx", "a/index.ts", "x.ts"]);
        let of =
            |change: &Move, names: &[&str]| after(&files, change, Called::Module, "x.ts", names);
        assert_eq!(
            of(&moved("a.tsx", "n.tsx"), &["./a", "./a.tsx"]),
            ["=", "./n.tsx"]
        );
        assert_eq!(of(&moved("a.ts", "n.ts"), &["./a"]), ["./n"]);
        let change = directory_moved("a", "n");
        assert_eq!(
            of(&change, &["./a", "./a/", "./a/index", "./a/deep/x.js"]),
            ["=", "./n/", "./n/index", "./n/deep/x.js"]
        );
    }

    #[test]
    fn n17_a_directory_moves_with_what_it_has() {
        let files = project(&["src/lib/a.ts", "src/lib/b/c.ts", "src/x.ts"]);
        let change = directory_moved("src/lib", "packages/core/lib");
        assert_eq!(
            after(
                &files,
                &change,
                Called::Module,
                "src/x.ts",
                &["./lib/a", "./lib/b/c.js"]
            ),
            ["../packages/core/lib/a", "../packages/core/lib/b/c.js"]
        );
        assert_eq!(
            after(
                &files,
                &change,
                Called::Module,
                "src/lib/b/c.ts",
                &["../a", "../../x", "../../lib/a"]
            ),
            ["=", "../../../../src/x", "="]
        );
    }

    fn with_aliases(config: &'static str) -> Project {
        let mut files = project(&["src/a.ts", "src/x.ts", "src/deep/b.ts", "test/t.ts"]);
        files.0.insert("tsconfig.json", config);
        files
    }

    #[test]
    fn n17_an_alias_stays_an_alias() {
        let files = with_aliases(
            "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"], \"@deep/*\": [\"src/deep/*\"] } } }",
        );
        let of = |change: &Move, document: &str, names: &[&str]| {
            after(&files, change, Called::Module, document, names)
        };
        let change = moved("src/a.ts", "src/deep/a.ts");
        assert_eq!(
            of(
                &change,
                "test/t.ts",
                &["@/a", "@/a.js", "@/x", "@/missing", "@scope/a"]
            ),
            ["@/deep/a", "@/deep/a.js", "=", "=", "="]
        );
        // Out of what the alias stands for: a path.
        let change = moved("src/a.ts", "test/a.ts");
        assert_eq!(of(&change, "src/x.ts", &["@/a"]), ["../test/a"]);
        // The aliases of the file that moved lead where they did.
        assert_eq!(of(&change, "src/a.ts", &["@/x", "./x"]), ["=", "../src/x"]);
        // Another alias is better than a path.
        let files = with_aliases(
            "{ \"compilerOptions\": { \"paths\": { \"@a\": [\"src/a\"], \"~/*\": [\"test/*\"] } } }",
        );
        let of = |change: &Move, names: &[&str]| {
            after(&files, change, Called::Module, "src/x.ts", names)
        };
        assert_eq!(of(&change, &["~/t", "@a"]), ["=", "~/a"]);
        assert_eq!(of(&moved("test/t.ts", "src/t.ts"), &["~/t"]), ["./t"]);
    }

    /// The configuration is changed instead: `src/lib/*` is `lib/*` in it.
    #[test]
    fn n17_the_directory_an_alias_stands_for_moves() {
        let config = "{ \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": { \"@deep/*\": [\"src/deep/*\"] } } }";
        let files = with_aliases(config);
        let change = directory_moved("src/deep", "lib");
        assert_eq!(
            after(
                &files,
                &change,
                Called::Module,
                "src/x.ts",
                &["@deep/b", "src/deep/b"]
            ),
            ["=", "lib/b"]
        );
        assert_eq!(
            after(
                &files,
                &change,
                Called::Path,
                "tsconfig.json",
                &["src/deep/*", "./src/deep", "src", "./src/a.ts"]
            ),
            ["lib/*", "./lib", "=", "="]
        );
    }

    #[test]
    fn n17_a_configuration_extends_another_one_and_refers_to_others() {
        let mut files = with_aliases("{ \"extends\": \"./config/base\" }");
        files.0.insert(
            "config/base.json",
            "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"../src/*\"] } } }",
        );
        let change = moved("src/a.ts", "src/n.ts");
        let of = |files: &Project| after(files, &change, Called::Module, "test/t.ts", &["@/a"]);
        assert_eq!(of(&files), ["@/n"]);
        let files = with_aliases(
            "{ \"files\": [], \"references\": [{ \"path\": \"./tsconfig.app.json\" }] }",
        );
        let mut files = files;
        files.0.insert(
            "tsconfig.app.json",
            "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"] } } }",
        );
        assert_eq!(of(&files), ["@/n"]);
        // One that extends itself ends.
        let files = with_aliases("{ \"extends\": \"./tsconfig.json\" }");
        assert_eq!(of(&files), ["="]);
    }

    #[test]
    fn n17_styles_and_addresses() {
        let files = project(&[
            "s/_a.scss",
            "s/x.scss",
            "s/i.png",
            "index.html",
            "d/_index.scss",
        ]);
        let change = moved("s/_a.scss", "s/new/_b.scss");
        assert_eq!(
            after(
                &files,
                &change,
                Called::Style,
                "s/x.scss",
                &["a", "./a", "_a.scss", "sass"]
            ),
            ["new/b", "./new/b", "new/_b.scss", "="]
        );
        let change = moved("d/_index.scss", "d/_main.scss");
        assert_eq!(
            after(&files, &change, Called::Style, "s/x.scss", &["../d"]),
            ["../d/main"]
        );
        let change = moved("s/i.png", "img/i.png");
        assert_eq!(
            after(
                &files,
                &change,
                Called::Address,
                "index.html",
                &[
                    "s/i.png",
                    "./s/i.png#x",
                    "/s/i.png",
                    "https://s/i.png",
                    "s/i"
                ]
            ),
            ["img/i.png", "./img/i.png#x", "/img/i.png", "=", "="]
        );
        // A page that moved: what is no file of the project stays.
        let change = moved("index.html", "public/index.html");
        assert_eq!(
            after(
                &files,
                &change,
                Called::Address,
                "index.html",
                &["s/i.png", "about"]
            ),
            ["../s/i.png", "="]
        );
    }

    /// N54, NV-191: which file a name is: from the directory of the text, by an alias, without its end; a package, a page
    /// of the web and a file that is not there are none.
    #[test]
    fn n54_nv191_the_files_that_are_named() {
        let mut files = project(&["src/a.ts", "src/lib/index.ts", "src/b.css", "src/logo.svg"]);
        let config = "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"] } } }";
        files.0.insert("tsconfig.json", config);
        let named =
            |name: &str, called| files_named(&files, "src/main.ts", &[(name, called)]).remove(0);
        for (name, file) in [
            ("./a", Some("src/a.ts")),
            ("./a.js", Some("src/a.ts")),
            ("./lib", Some("src/lib/index.ts")),
            ("./lib/", Some("src/lib/index.ts")),
            ("@/a", Some("src/a.ts")),
            ("./logo.svg?raw", Some("src/logo.svg")),
            ("./none", None),
            ("../../a", None),
            ("a", None),
            ("node:fs", None),
            ("/src/a.ts", None),
        ] {
            assert_eq!(named(name, Called::Module).as_deref(), file, "{name}");
        }
        for (name, file) in [
            ("b.css", Some("src/b.css")),
            ("/src/b.css", Some("src/b.css")),
            ("./logo.svg#part", Some("src/logo.svg")),
            ("https://example.com/b.css", None),
            ("./b", None),
            ("#part", None),
        ] {
            assert_eq!(named(name, Called::Address).as_deref(), file, "{name}");
        }
        assert_eq!(named("./b", Called::Style).as_deref(), Some("src/b.css"));
    }
}
