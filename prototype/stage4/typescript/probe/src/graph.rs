//! A plugin of several files: from the entry file along relative imports, each file transformed on
//! its own; the engine gets "module name → JavaScript" and the table of resolved imports.
//!
//! Rules (question 5 of the probe):
//! - `webcyclone:plugin` is the SDK, given by the host;
//! - `./x` and `../x` are files of the plugin: `x.ts` as written, `x.js` meaning `x.ts`, or without an
//!   extension `x.ts`, then `x/index.ts`; never outside the folder of the plugin;
//! - anything else (`lodash`, `@scope/x`, `node:fs`, `/abs`) is refused with the place of the import.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Component, Path, PathBuf},
};

use crate::{engine::{self, Graph}, problem::Problem, t1};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// T1 with a source map.
    Oxc,
    /// T1, but only what can be erased; still printed anew.
    OxcErasable,
    /// Path (a) on T1: the parser of oxc and our eraser, no map.
    OxcBlank,
    #[cfg(feature = "swc")]
    SwcStripOnly,
    #[cfg(feature = "swc")]
    SwcTransform,
}

pub struct Built {
    pub graph: Graph,
    /// Module → JSON of its source map, for the ways that print anew.
    pub maps: BTreeMap<String, String>,
    /// Module → TypeScript.
    pub sources: BTreeMap<String, String>,
}

pub fn build(root: &Path, entry: &str, how: How) -> Result<Built, Vec<Problem>> {
    let mut built = Built {
        graph: Graph::default(),
        maps: BTreeMap::new(),
        sources: BTreeMap::new(),
    };
    let mut problems = Vec::new();
    let mut queue = VecDeque::from([entry.to_owned()]);
    let mut seen = BTreeSet::from([entry.to_owned()]);
    while let Some(module) = queue.pop_front() {
        let source = match std::fs::read_to_string(root.join(&module)) {
            Ok(source) => source,
            Err(error) => {
                problems.push(Problem {
                    code: "plugin.missing-file",
                    file: module.clone(),
                    position: crate::position::Position { line: 0, character: 0 },
                    message: format!("cannot read the file: {error}"),
                    fix: String::new(),
                });
                continue;
            }
        };
        let imports = match t1::imports(&module, &source) {
            Ok(imports) => imports,
            Err(found) => {
                problems.extend(found);
                continue;
            }
        };
        for import in imports.iter().filter(|import| !import.type_only) {
            match resolve(root, &module, &import.specifier) {
                Ok(target) => {
                    built
                        .graph
                        .resolved
                        .insert((module.clone(), import.specifier.clone()), target.clone());
                    if target != engine::SDK_NAME && seen.insert(target.clone()) {
                        queue.push_back(target);
                    }
                }
                Err((code, message, fix)) => {
                    problems.push(Problem::at(&module, &source, code, import.start + 1, message, fix));
                }
            }
        }
        match transform(&module, &source, how) {
            Ok((code, map)) => {
                built.graph.modules.insert(module.clone(), code);
                if let Some(map) = map {
                    built.maps.insert(module.clone(), map);
                }
            }
            Err(found) => problems.extend(found),
        }
        built.sources.insert(module, source);
    }
    if problems.is_empty() {
        Ok(built)
    } else {
        Err(problems)
    }
}

pub fn transform(module: &str, source: &str, how: How) -> Result<(String, Option<String>), Vec<Problem>> {
    match how {
        How::Oxc | How::OxcErasable => t1::transform(
            module,
            source,
            t1::Options {
                source_map: true,
                erasable_only: how == How::OxcErasable,
            },
        )
        .map(|js| (js.code, js.map)),
        How::OxcBlank => crate::blank::strip(module, source).map(|code| (code, None)),
        #[cfg(feature = "swc")]
        How::SwcStripOnly => crate::swc::transform(module, source, crate::swc::Mode::StripOnly, false)
            .map(|js| (js.code, None)),
        #[cfg(feature = "swc")]
        How::SwcTransform => crate::swc::transform(module, source, crate::swc::Mode::Transform, true)
            .map(|js| (js.code, js.map)),
    }
}

type Refusal = (&'static str, String, String);

/// The module an import names, by the rules above.
pub fn resolve(root: &Path, base: &str, specifier: &str) -> Result<String, Refusal> {
    if specifier == engine::SDK_NAME {
        return Ok(specifier.to_owned());
    }
    if !(specifier.starts_with("./") || specifier.starts_with("../")) {
        let (message, fix) = if specifier.starts_with("node:") {
            (
                format!("`{specifier}` is a module of Node.js; plugins run in their own engine, not in Node.js"),
                "use the services of `webcyclone:plugin`".to_owned(),
            )
        } else if specifier.starts_with('/') || specifier.contains(':') {
            (
                format!("`{specifier}` is not a file of the plugin"),
                "import files of the plugin with a path that starts with `./` or `../`".to_owned(),
            )
        } else {
            (
                format!("`{specifier}` is a package of npm; plugins of API 0.4 have no dependencies from npm"),
                "copy the code you need into the folder of the plugin and import it with `./`".to_owned(),
            )
        };
        return Err(("plugin.npm-import", message, fix));
    }
    let directory = Path::new(base).parent().unwrap_or(Path::new(""));
    let Some(joined) = normalize(&directory.join(specifier)) else {
        return Err((
            "plugin.outside",
            format!("`{specifier}` leads outside the folder of the plugin"),
            "keep every file of the plugin inside its folder".to_owned(),
        ));
    };
    let name = joined.to_string_lossy().replace('\\', "/");
    let candidates: Vec<String> = if name.ends_with(".ts") {
        vec![name.clone()]
    } else if let Some(stem) = name.strip_suffix(".js") {
        vec![format!("{stem}.ts")]
    } else {
        vec![format!("{name}.ts"), format!("{name}/index.ts")]
    };
    for candidate in &candidates {
        if root.join(candidate).is_file() {
            return Ok(candidate.clone());
        }
    }
    Err((
        "plugin.missing-file",
        format!("`{specifier}` names no file: tried {}", candidates.join(", ")),
        "fix the path; a folder is imported through its `index.ts`".to_owned(),
    ))
}

fn normalize(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::Normal(part) => out.push(part),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}
