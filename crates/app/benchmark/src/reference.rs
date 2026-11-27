//! The reference project of decision 2 of the plan of stage 2: `microsoft/TypeScript` of a release tag,
//! downloaded once with its sum into the cache of the benchmark (`docs/decisions/0034`). The repository has
//! the version, the sum and what is written into the project, not the files.
//!
//! The project gets a directory of ours, [`DIRECTORY`]: the files of the editor typed in with the language
//! server (`source.rs`), and a `tsconfig.json` that makes them one program with the compiler of TypeScript,
//! so the server answers for them as for a file of a large project. Nothing else of the project changes.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    fetch::{self, Archive, Sum},
    source::{self, SourceFile},
};

/// The release, as stage 0 measured it (docs/plans/stage-0/report-bench.md).
pub const TAG: &str = "v6.0.3";
const COMMIT: &str = "050880ce59e30b356b686bd3144efe24f875ebc8";
/// Of the archive GitHub gives for the commit.
const SHA256: &str = "43d388f7fc6511ae105f23f4779e1c8df96f6dfa003025b70249816089609f5b";

/// A file of 5 thousand lines of the project itself: 5065 lines, 231 KB.
pub const FILE_OF_5K_LINES: &str = "src/compiler/transformers/es2015.ts";

/// Ours, inside the project.
pub const DIRECTORY: &str = "webcyclone-benchmark";

/// The files of ours are one program with the compiler: the completions of the server are those of a
/// large project, with the names it can import.
const TSCONFIG: &str = r#"{
    "compilerOptions": {
        "target": "es2020",
        "lib": ["es2020", "dom"],
        "module": "NodeNext",
        "moduleResolution": "NodeNext",
        "strict": true,
        "skipLibCheck": true,
        "noEmit": true,
        "types": []
    },
    "include": ["*.ts", "../src/compiler/**/*"]
}
"#;

/// What the files of `source.rs` use and do not declare, so the server finds few errors in them: a file of
/// a project is not red from top to bottom.
const GLOBALS: &str = "\
// What the files of the benchmark use (crates/app/benchmark/src/source.rs and the typed lines).
interface Identified<T> { readonly id: T }
interface Priced { readonly price: number }
interface Selectable<T> { select(id: string): T | undefined }
interface Source {
  readonly name: string;
  query(query: string, options: { signal?: AbortSignal; retries: number }): Promise<{ readonly rows: readonly unknown[] }>;
}
declare class Table<T> { constructor(name: string, limit: number); protected readonly first?: T }
declare function translate(key: string): string;
declare function sql(strings: TemplateStringsArray, ...values: unknown[]): string;
declare const prices: readonly number[];
declare const limit: number;
declare function log(...values: unknown[]): void;
";

pub fn archive() -> Archive {
    Archive {
        url: format!("https://github.com/microsoft/TypeScript/archive/{COMMIT}.tar.gz"),
        sum: Sum::Sha256(SHA256.into()),
        top: Some(format!("TypeScript-{COMMIT}")),
    }
}

/// Where a file of `source.rs` is in the reference project.
pub fn path_of(file: SourceFile) -> String {
    let name = file.path.rsplit('/').next().unwrap_or(file.path);
    format!("{DIRECTORY}/{name}")
}

/// The project, downloaded if it is not in the cache yet, with the files of ours.
pub fn prepare(cache: &Path, say: &mut dyn FnMut(&str)) -> Result<PathBuf, String> {
    let root = cache.join(format!("typescript-{TAG}"));
    fetch::fetch(&archive(), &root, say)?;
    if !root.join(FILE_OF_5K_LINES).is_file() {
        return Err(format!(
            "{} has no {FILE_OF_5K_LINES}: remove the directory, the next run downloads it again",
            root.display()
        ));
    }
    write_ours(&root).map_err(|error| format!("cannot write into {}: {error}", root.display()))?;
    Ok(root)
}

/// Writes what is not as it must be: a run that was stopped may have saved what it typed.
fn write_ours(root: &Path) -> io::Result<()> {
    let directory = root.join(DIRECTORY);
    fs::create_dir_all(&directory)?;
    let mut files = vec![
        ("tsconfig.json".to_owned(), TSCONFIG.to_owned()),
        ("globals.d.ts".to_owned(), GLOBALS.to_owned()),
    ];
    for file in source::FILES {
        let path = path_of(file);
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        files.push((name, file.text()));
    }
    for (name, text) in files {
        let path = directory.join(name);
        if fs::read(&path).ok().as_deref() != Some(text.as_bytes()) {
            fs::write(path, text)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa1_the_files_of_ours_are_written_once_and_put_back_when_they_changed() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        write_ours(root).unwrap();
        for file in source::FILES {
            let text = fs::read_to_string(root.join(path_of(file))).unwrap();
            assert_eq!(text, file.text(), "{}", file.path);
        }
        let medium = root.join(path_of(source::MEDIUM));
        assert_eq!(path_of(source::MEDIUM), "webcyclone-benchmark/medium.ts");
        fs::write(&medium, "typed").unwrap();
        write_ours(root).unwrap();
        assert_eq!(fs::read_to_string(&medium).unwrap(), source::MEDIUM.text());
        let names = fs::read_dir(root.join(DIRECTORY)).unwrap().count();
        assert_eq!(names, 2 + source::FILES.len());
        assert!(TSCONFIG.contains("\"../src/compiler/**/*\""));
    }

    /// The pinned archive is the one of the tag.
    #[test]
    fn qa1_the_reference_project_is_a_release_of_typescript() {
        let archive = archive();
        assert!(
            archive
                .url
                .starts_with("https://github.com/microsoft/TypeScript/archive/")
        );
        assert!(archive.url.ends_with(&format!("{COMMIT}.tar.gz")));
        assert_eq!(COMMIT.len(), 40);
        assert_eq!(SHA256.len(), 64);
    }
}
