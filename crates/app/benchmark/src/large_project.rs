//! A project of 100 thousand files for Search Everywhere: the target of the plan of stage 2 (decision 2) is
//! the first results by name within 100 ms once the list of files is built. This code writes it, so the
//! repository does not have it; it is the same every time.
//!
//! A monorepo of packages with features, each with components, hooks, utilities, tests and styles, named
//! the way a product names them. Besides the files of the list there is `dist/`, which `.gitignore` leaves
//! out: the list must not have it.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The files of the list, `.gitignore` among them.
pub const FILES: usize = 100_000;

/// The files that `.gitignore` leaves out.
pub const LEFT_OUT: usize = 500;

/// What the files say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contents {
    /// Empty files: the list of names is all that is measured, and empty files take no blocks of the disk.
    Empty,
    /// A line each, with the name in it: for the search of text.
    Lines,
}

/// Queries of the measurement and the file that is the best for each. A name that every package has is
/// best in the package with the shortest path, and of those in the first one by the alphabet: `api`.
pub const QUERIES: [(&str, &str); 3] = [
    (
        "UserProfileCard",
        "packages/api/src/features/profile/components/UserProfileCard.tsx",
    ),
    (
        "useorders",
        "packages/api/src/features/orders/hooks/useOrders.ts",
    ),
    ("billing/format", "packages/billing/src/utils/format.ts"),
];

const PACKAGES: [&str; 20] = [
    "app", "web", "admin", "core", "ui-kit", "api", "auth", "billing", "search", "editor",
    "charts", "forms", "i18n", "router", "store", "testing", "utils", "workers", "mobile", "docs",
];

const FEATURES: [&str; 24] = [
    "users",
    "orders",
    "products",
    "cart",
    "checkout",
    "payments",
    "invoices",
    "reports",
    "settings",
    "profile",
    "dashboard",
    "notifications",
    "messages",
    "files",
    "calendar",
    "tasks",
    "projects",
    "teams",
    "analytics",
    "audit",
    "help",
    "onboarding",
    "inventory",
    "shipping",
];

const PARTS: [&str; 20] = [
    "Card", "List", "Item", "Form", "Header", "Footer", "Modal", "Panel", "Table", "Row", "Button",
    "Badge", "Avatar", "Chart", "Filter", "Toolbar", "Menu", "Tabs", "Dialog", "Field",
];

const PREFIXES: [&str; 10] = [
    "", "User", "Order", "Product", "Main", "Side", "Quick", "Detail", "Summary", "Empty",
];

const UTILITIES: [&str; 8] = [
    "format", "parse", "validate", "convert", "compare", "group", "sort", "merge",
];

/// The paths of the files of the list, relative to the root, in the order they are written: without the
/// disk, for tests in memory.
pub fn paths() -> impl Iterator<Item = String> {
    let root = ["package.json".to_owned(), ".gitignore".to_owned()].into_iter();
    let packages = PACKAGES.into_iter().flat_map(package);
    root.chain(packages).take(FILES)
}

/// The files of one package, more than its share: [`paths`] takes as many as it needs.
fn package(name: &'static str) -> impl Iterator<Item = String> {
    let base = format!("packages/{name}");
    let top = [
        format!("{base}/package.json"),
        format!("{base}/tsconfig.json"),
        format!("{base}/README.md"),
        format!("{base}/src/index.ts"),
    ];
    let utilities = UTILITIES.map(|utility| format!("{base}/src/utils/{utility}.ts"));
    let features = FEATURES.into_iter().flat_map(move |feature| {
        let base = format!("packages/{name}/src/features/{feature}");
        feature_files(base, feature)
    });
    top.into_iter().chain(utilities).chain(features)
}

fn feature_files(base: String, feature: &'static str) -> impl Iterator<Item = String> {
    let pascal = pascal(feature);
    let singular = pascal.strip_suffix('s').unwrap_or(&pascal).to_owned();
    let mut files = vec![format!("{base}/index.ts")];
    for (number, prefix) in PREFIXES.into_iter().enumerate() {
        for part in PARTS {
            let component = format!("{prefix}{singular}{part}");
            files.push(format!("{base}/components/{component}.tsx"));
            if number < 2 {
                files.push(format!("{base}/components/{component}.test.tsx"));
                files.push(format!("{base}/components/{component}.module.scss"));
            }
        }
    }
    for hook in [
        pascal.clone(),
        format!("{singular}Form"),
        format!("{singular}Filter"),
    ] {
        files.push(format!("{base}/hooks/use{hook}.ts"));
        files.push(format!("{base}/hooks/use{hook}.test.ts"));
    }
    for utility in UTILITIES {
        files.push(format!("{base}/utils/{utility}-{feature}.ts"));
    }
    files.into_iter()
}

fn pascal(word: &str) -> String {
    let mut characters = word.chars();
    let first = characters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(characters).collect()
}

/// What [`write`] made.
#[derive(Debug, PartialEq, Eq)]
pub struct LargeProject {
    pub root: PathBuf,
    /// Of the list.
    pub files: usize,
    pub directories: usize,
}

/// Writes the project into `root`, which is made. A directory that exists already is not written to.
pub fn write(root: &Path, contents: Contents) -> io::Result<LargeProject> {
    write_first(root, FILES, contents)
}

/// The same with the first files of the list only, and with `dist/`: for a quick check.
pub fn write_first(root: &Path, files: usize, contents: Contents) -> io::Result<LargeProject> {
    let paths = paths().take(files);
    fs::create_dir(root)?;
    let mut directories = std::collections::BTreeSet::new();
    let mut files = 0;
    for path in paths {
        let file = root.join(&path);
        if let Some(parent) = path.rsplit_once('/').map(|(parent, _)| parent)
            && directories.insert(parent.to_owned())
        {
            fs::create_dir_all(root.join(parent))?;
        }
        let text = match (path.as_str(), contents) {
            (".gitignore", _) => "dist/\nnode_modules/\n".to_owned(),
            (_, Contents::Empty) => String::new(),
            (path, Contents::Lines) => format!("export const name = '{path}';\n"),
        };
        fs::write(file, text)?;
        files += 1;
    }
    fs::create_dir(root.join("dist"))?;
    for number in 0..LEFT_OUT {
        fs::write(root.join(format!("dist/chunk-{number:03}.js")), "")?;
    }
    Ok(LargeProject {
        root: root.to_owned(),
        files,
        directories: directories.len(),
    })
}
