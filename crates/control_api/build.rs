//! Puts the documentation for agents, `docs/agent` of the repository, into the crate (AG-7; docs/decisions/0100): every
//! file under it, found by walking the directory, so that a page or an example added there is what `docs.get` and the
//! resources of MCP give without a line of code. Cargo runs this again when anything in the directory changes.
//!
//! The list goes to `$OUT_DIR/agent_docs.rs` as `include_str!` of each file: a file that is not UTF-8 text stops the
//! build with its name. Hidden files (`.DS_Store`) are not documentation; a symbolic link stops the build, as nothing
//! outside the directory may become a page.

use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let root = manifest.join("../../docs/agent");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    walk(&root, "", &mut files);
    files.sort();
    let mut out = String::from(
        "/// Every file of `docs/agent`: its path from there, with `/`, and its text, in the order of the paths.\n\
         pub(crate) const FILES: &[(&str, &str)] = &[\n",
    );
    for (relative, absolute) in files {
        let _ = writeln!(out, "    ({relative:?}, include_str!({absolute:?})),");
    }
    out.push_str("];\n");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("set by cargo"));
    fs::write(out_dir.join("agent_docs.rs"), out)
        .expect("the list of the documentation is written");
}

fn walk(dir: &Path, prefix: &str, files: &mut Vec<(String, String)>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        let name = entry.file_name();
        let name = name
            .to_str()
            .unwrap_or_else(|| panic!("{}: a name that is not UTF-8", entry.path().display()));
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let kind = fs::symlink_metadata(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .file_type();
        assert!(
            !kind.is_symlink(),
            "{}: a symbolic link in docs/agent; put the file itself there",
            path.display()
        );
        let relative = format!("{prefix}{name}");
        if kind.is_dir() {
            walk(&path, &format!("{relative}/"), files);
        } else if kind.is_file() {
            let absolute = path
                .canonicalize()
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            files.push((relative, absolute.display().to_string()));
        }
    }
}
