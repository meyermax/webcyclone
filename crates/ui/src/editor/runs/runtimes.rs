//! What may run the files of JavaScript (R18, RN-90, docs/decisions/0201): Node.js, Bun and Deno that the shell of the person
//! finds, and the other versions that nvm, fnm, asdf or Homebrew keep beside them. No program is asked for its version: the
//! directories have it in their names.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

/// The names of the programs with the ones of the products.
const PROGRAMS: [(&str, &str); 3] = [("node", "Node.js"), ("bun", "Bun"), ("deno", "Deno")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    /// `Node.js 24.1.0`.
    pub name: String,
    pub program: PathBuf,
}

/// `v24.1.0`, `24.1.0`, `24.1.0_1`: the numbers.
fn version_of(name: &str) -> Option<Vec<u32>> {
    let name = name.strip_prefix('v').unwrap_or(name);
    let name = name.split(['_', '-']).next()?;
    let numbers: Option<Vec<u32>> = name.split('.').map(|part| part.parse().ok()).collect();
    numbers.filter(|numbers| numbers.len() >= 2)
}

/// The directory above a program that is called as its version, and the way from it to the program.
fn place_of(program: &Path) -> Option<(&Path, &Path)> {
    let directory = program.ancestors().skip(1).find(|directory| {
        let name = directory.file_name().and_then(|name| name.to_str());
        name.and_then(version_of).is_some()
    })?;
    Some((directory, program.strip_prefix(directory).ok()?))
}

fn shown(numbers: &[u32]) -> String {
    let numbers: Vec<String> = numbers.iter().map(u32::to_string).collect();
    numbers.join(".")
}

/// The programs of a `PATH`, the first one of each name with what stands beside it. Reads the disk.
pub fn found(path: &str) -> Vec<Runtime> {
    let mut found = Vec::new();
    for (program, title) in PROGRAMS {
        let mut directories = env::split_paths(path).filter(|it| it.is_absolute());
        let first = directories.find_map(|directory| {
            let program = directory.join(program);
            program.is_file().then_some(program)
        });
        let Some(first) = first else {
            continue;
        };
        // Shims and links lead to where the version is.
        let real = first.canonicalize().unwrap_or_else(|_| first.clone());
        let Some((own, way)) = place_of(&real) else {
            found.push(Runtime {
                name: title.to_owned(),
                program: first,
            });
            continue;
        };
        let beside = own.parent().and_then(|all| fs::read_dir(all).ok());
        let beside = beside.into_iter().flatten().flatten();
        let mut versions: Vec<(Vec<u32>, PathBuf)> = beside
            .filter_map(|entry| {
                let version = version_of(entry.file_name().to_str()?)?;
                let program = entry.path().join(way);
                program.is_file().then_some((version, program))
            })
            .collect();
        versions.sort_by(|one, other| other.cmp(one));
        found.extend(versions.into_iter().map(|(version, program)| Runtime {
            name: format!("{title} {}", shown(&version)),
            program,
        }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-90: the versions beside the first program of the `PATH`, the newest one first; a program without a version is there
    /// by its name.
    #[test]
    fn r18_rn90_the_runtimes_of_a_path() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        let put = |path: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "").unwrap();
        };
        for version in ["v20.11.0", "v24.1.0", "v9.0.0"] {
            put(&format!(".nvm/versions/node/{version}/bin/node"));
        }
        fs::create_dir_all(root.join(".nvm/versions/node/v18.0.0/bin")).unwrap();
        put("bin/deno");
        put("other/node");
        let path = [
            root.join("nowhere"),
            root.join(".nvm/versions/node/v20.11.0/bin"),
            root.join("other"),
            root.join("bin"),
        ];
        let path = env::join_paths(path).unwrap();
        let found = found(path.to_str().unwrap());
        let names: Vec<&str> = found.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(
            names,
            ["Node.js 24.1.0", "Node.js 20.11.0", "Node.js 9.0.0", "Deno"]
        );
        assert_eq!(
            found[0].program,
            root.join(".nvm/versions/node/v24.1.0/bin/node")
        );
        assert_eq!(found[3].program, root.join("bin/deno"));
    }

    /// The names of the directories of nvm, asdf and Homebrew.
    #[test]
    fn r18_rn90_a_version_in_a_name() {
        assert_eq!(version_of("v24.1.0"), Some(vec![24, 1, 0]));
        assert_eq!(version_of("25.2.1_1"), Some(vec![25, 2, 1]));
        for name in ["node", "bin", "24", "v", "lts.x"] {
            assert_eq!(version_of(name), None, "{name}");
        }
    }
}
