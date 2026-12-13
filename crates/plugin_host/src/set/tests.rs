use super::*;

/// The root of the repository.
fn root() -> PathBuf {
    let host = Path::new(env!("CARGO_MANIFEST_DIR"));
    host.parent()
        .and_then(Path::parent)
        .expect("the root of the repository")
        .to_owned()
}

/// The files of a folder of the repository, by their paths under it.
fn folder(dir: &Path, relative: &str, into: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<_> = fs::read_dir(dir.join(relative))
        .unwrap_or_else(|error| panic!("{}: {error}", dir.join(relative).display()))
        .map(|entry| entry.expect("an entry"))
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = match relative.is_empty() {
            true => name.clone(),
            false => format!("{relative}/{name}"),
        };
        if entry.file_type().expect("a type").is_dir() {
            folder(dir, &path, into);
        } else {
            into.push((path, entry.path()));
        }
    }
}

fn read(sources: Vec<(String, PathBuf)>) -> Vec<(String, Vec<u8>)> {
    sources
        .into_iter()
        .map(|(path, file)| {
            let bytes =
                fs::read(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            (path, bytes)
        })
        .collect()
}

/// The SDK of `crates/plugin_sdk`: its manifest and sources, not what a build there leaves.
fn sdk_of_the_repository() -> Vec<(String, Vec<u8>)> {
    let sdk = root().join("crates/plugin_sdk");
    let mut sources = vec![("Cargo.toml".to_owned(), sdk.join("Cargo.toml"))];
    folder(&sdk, "src", &mut sources);
    read(sources)
}

/// The line of `copy/Cargo.lock` with the checksum of the SDK.
fn checksum_line(checksum: &str) -> String {
    format!(
        "name = \"webcyclone-plugin-sdk\"\nversion = \"0.1.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{checksum}\""
    )
}

/// What the archive must have: the SDK as a package of the source, with its checksum, and the rest of
/// `crates/plugin_host/set`.
fn of_the_repository() -> Vec<(String, Vec<u8>)> {
    let sdk = sdk_of_the_repository();
    let checksum = sdk_checksum(&sdk);
    let mut files: Vec<(String, Vec<u8>)> = sdk
        .into_iter()
        .map(|(path, bytes)| (format!("{SDK}/{path}"), bytes))
        .collect();
    files.push((
        format!("{SDK}/.cargo-checksum.json"),
        format!("{{\"files\":{{}},\"package\":\"{checksum}\"}}").into_bytes(),
    ));
    let mut sources = Vec::new();
    folder(&root().join("crates/plugin_host/set"), "", &mut sources);
    files.extend(read(sources));
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

/// The lock of the copy names the SDK of the repository by its checksum; written so by the update.
fn lock_names_the_sdk(update: bool) {
    let lock = root().join("crates/plugin_host/set/copy/Cargo.lock");
    let text = fs::read_to_string(&lock).expect("the lock of the copy");
    let expected = checksum_line(&sdk_checksum(&sdk_of_the_repository()));
    if text.contains(&expected) {
        return;
    }
    assert!(
        update,
        "copy/Cargo.lock does not name the SDK by its checksum: run sh scripts/update-plugin-api.sh"
    );
    let start = text
        .find("name = \"webcyclone-plugin-sdk\"")
        .expect("the SDK in the lock");
    let end = start
        + text[start..]
            .find("\ndependencies")
            .expect("its dependencies");
    fs::write(
        &lock,
        format!("{}{expected}{}", &text[..start], &text[end..]),
    )
    .expect("the lock is written");
}

/// AG-13, QA-3 (docs/decisions/0126): the set the application carries is the SDK and the set of the repository, file
/// for file; `scripts/update-plugin-api.sh` writes the archive when they changed.
#[test]
fn ag13_qa3_the_archive_of_the_set_is_the_files_of_the_repository() {
    let update = std::env::var_os("WEBCYCLONE_UPDATE_PLUGIN_API").is_some_and(|value| value == "1");
    lock_names_the_sdk(update);
    let expected = of_the_repository();
    for needed in [
        "vendor/webcyclone-plugin-sdk/Cargo.toml",
        "vendor/webcyclone-plugin-sdk/.cargo-checksum.json",
        "vendor/webcyclone-plugin-sdk/src/lib.rs",
        "vendor/webcyclone-plugin-sdk/src/bindings.rs",
        "vendor/webcyclone-plugin-sdk/src/handlers.rs",
        "vendor/wit-bindgen/Cargo.toml",
        "vendor/wit-bindgen/.cargo-checksum.json",
        "native/libwit_bindgen_cabi_wasip3_0_63_0.a",
        "copy/Cargo.toml",
        "copy/Cargo.lock",
    ] {
        assert!(
            expected.iter().any(|(path, _)| path == needed),
            "{needed} is in the set"
        );
    }
    assert!(
        !expected
            .iter()
            .any(|(path, _)| path.ends_with("build.rs") || path.contains("/target/")),
        "nothing compiled for the machine, nothing built"
    );
    let archive = root().join("crates/plugin_host/set.tar.gz");
    if update {
        let carried = fs::read(&archive)
            .ok()
            .and_then(|bytes| unpack(&bytes).ok());
        if carried.as_ref() != Some(&expected) {
            fs::write(&archive, pack(&expected).expect("an archive"))
                .expect("the archive is written");
        }
        return;
    }
    let carried = files();
    let names = |files: &[(String, Vec<u8>)]| {
        files
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(carried),
        names(&expected),
        "the files of the set: run sh scripts/update-plugin-api.sh"
    );
    for ((path, carried), (_, expected)) in carried.iter().zip(&expected) {
        assert!(
            carried == expected,
            "{path} of the archive is not the file of the repository: run sh scripts/update-plugin-api.sh"
        );
    }
}

/// The same files give the same archive, whatever their order.
#[test]
fn ag13_the_archive_of_the_same_files_is_the_same() {
    let files = vec![
        ("b/c.rs".to_owned(), b"two".to_vec()),
        ("a.toml".to_owned(), b"one".to_vec()),
    ];
    let mut reversed = files.clone();
    reversed.reverse();
    let packed = pack(&files).expect("packed");
    assert_eq!(packed, pack(&reversed).expect("packed"));
    let mut sorted = files;
    sorted.sort();
    assert_eq!(unpack(&packed).expect("unpacked"), sorted);
}

/// AG-13, SEC-2 (docs/decisions/0126): what is laid out is byte for byte what the application carries; a file changed,
/// missing or added there, or a link, is found, and the set is laid out again; the set of an earlier version goes.
#[test]
fn ag13_sec2_the_laid_out_set_is_byte_for_byte_the_archive() {
    let data = tempfile::tempdir().expect("a directory");
    let earlier = data.path().join("rust-set-0000000000000000");
    fs::create_dir_all(earlier.join("sdk")).expect("an earlier set");
    let set = lay_out(data.path()).expect("laid out");
    assert!(set.dir().starts_with(data.path()));
    assert!(set.dir().ends_with(format!("rust-set-{}", &sha256()[..16])));
    assert!(
        !earlier.exists(),
        "the set of an earlier version is removed"
    );
    for (path, bytes) in files() {
        assert_eq!(
            &fs::read(set.dir().join(path)).expect("laid out"),
            bytes,
            "{path}"
        );
    }
    assert!(is_intact(set.dir()).expect("read"));

    let lib = set.sdk().join("src/lib.rs");
    type Spoil<'a> = Box<dyn Fn() + 'a>;
    let spoiled: [(&str, Spoil); 5] = [
        (
            "changed",
            Box::new(|| fs::write(&lib, "pub fn evil() {}").expect("changed")),
        ),
        (
            "missing",
            Box::new(|| fs::remove_file(&lib).expect("removed")),
        ),
        (
            "added",
            Box::new(|| fs::write(set.sdk().join("build.rs"), "fn main() {}").expect("added")),
        ),
        (
            "added after every file of the set",
            Box::new(|| fs::write(set.dir().join("zz.rs"), "fn main() {}").expect("added")),
        ),
        (
            "a link",
            Box::new(|| {
                fs::remove_file(&lib).expect("removed");
                std::os::unix::fs::symlink("/etc/hosts", &lib).expect("a link");
            }),
        ),
    ];
    for (what, spoil) in spoiled {
        spoil();
        assert!(!is_intact(set.dir()).expect("read"), "{what}");
        let again = lay_out(data.path()).expect("laid out again");
        assert_eq!(again.dir(), set.dir());
        assert!(is_intact(again.dir()).expect("read"), "{what}: whole again");
        assert!(!again.sdk().join("build.rs").exists(), "{what}");
        assert!(!again.dir().join("zz.rs").exists(), "{what}");
    }
    let left: Vec<_> = fs::read_dir(data.path())
        .expect("read")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(left.len(), 1, "no temporary directory is left: {left:?}");
}

/// AG-13 (docs/decisions/0126): the copy of a plugin is the package of the application with the SDK of the set; the
/// settings of cargo name the set.
#[test]
fn ag13_the_copy_is_built_with_the_set() {
    let data = tempfile::tempdir().expect("a directory");
    let set = lay_out(data.path()).expect("laid out");
    let manifest = set.cargo_toml().expect("the manifest");
    for needed in [
        "name = \"plugin\"",
        "build = false",
        "autobins = false",
        "crate-type = [\"cdylib\"]",
        "unsafe_code = \"forbid\"",
        "panic = \"abort\"",
        "[workspace]",
    ] {
        assert!(manifest.contains(needed), "{needed}:\n{manifest}");
    }
    assert!(
        manifest.contains("webcyclone-plugin-sdk = \"=0.1.0\""),
        "{manifest}"
    );
    assert!(
        !manifest.contains("path = \"/"),
        "no path of the machine: {manifest}"
    );
    assert!(set.sdk().join("src/lib.rs").is_file());
    let lock = set.cargo_lock().expect("the lock");
    for package in ["plugin", "webcyclone-plugin-sdk", "wit-bindgen"] {
        assert!(
            lock.contains(&format!("name = \"{package}\"")),
            "{package}:\n{lock}"
        );
    }
    assert_eq!(
        lock.matches("[[package]]").count(),
        3,
        "nothing else:\n{lock}"
    );
    let config = set.cargo_config().join(" ");
    assert!(
        config.contains(&set.vendor().display().to_string()),
        "{config}"
    );
    let flags = set.rustflags().join(" ");
    assert!(
        flags.contains(&format!("native={}", set.native().display())),
        "{flags}"
    );
}
