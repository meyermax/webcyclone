//! Reading the folder of a plugin: by the real path of every file (SEC-1), with the limits of a conversion.

use std::{fs, os::unix::fs::symlink, path::Path};

use futures_lite::future::block_on;
use webcyclone_plugin_typescript::{Limits, MAX_ENTRIES, read_folder};

use crate::{converter, places};

fn write(root: &Path, path: &str, text: &[u8]) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
    // The agents of protection of this machine may refuse the first write of a new file once (docs/decisions/0046).
    if fs::write(&path, text).is_err() {
        fs::write(&path, text).expect("a file");
    }
}

#[test]
fn sec1_a_symbolic_link_out_of_the_folder_is_refused_and_one_inside_is_read() {
    let outside = tempfile::tempdir().expect("a folder");
    write(outside.path(), "secret.ts", b"export const secret = 1;\n");
    write(outside.path(), "lib/other.ts", b"export const other = 2;\n");
    let plugin = tempfile::tempdir().expect("a folder");
    let root = plugin.path();
    write(
        root,
        "src/main.ts",
        b"import { util } from './util.ts';\nexport const x = util;\n",
    );
    write(root, "src/real/util.ts", b"export const util = 1;\n");
    symlink(root.join("src/real/util.ts"), root.join("src/util.ts")).expect("a link inside");
    symlink(outside.path().join("secret.ts"), root.join("src/secret.ts"))
        .expect("a link out of a file");
    symlink(outside.path().join("lib"), root.join("src/lib")).expect("a link out of a folder");
    // A link to a folder above: read once, not forever.
    symlink(root.join("src"), root.join("src/real/again")).expect("a cycle of folders");
    let problems = read_folder(root, &Limits::default()).expect_err("refused");
    assert_eq!(
        places(&problems),
        ["src/lib [plugin.outside]", "src/secret.ts [plugin.outside]"]
    );
    assert!(
        problems[1]
            .message
            .contains("outside of the folder of the plugin"),
        "{problems:#?}"
    );
    // Without the links out the plugin converts, the link inside too.
    fs::remove_file(root.join("src/secret.ts")).expect("removed");
    fs::remove_file(root.join("src/lib")).expect("removed");
    let files = read_folder(root, &Limits::default()).expect("read");
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["src/main.ts", "src/real/util.ts", "src/util.ts"]
    );
    let converted = block_on(converter().convert_folder(
        root.to_owned(),
        "src/main.ts".to_owned(),
        Limits::default(),
    ))
    .expect("converted");
    assert_eq!(converted.order, ["src/util.ts", "src/main.ts"]);
}

#[test]
fn pl16_a_folder_with_too_much_is_refused_without_reading_it_all() {
    let plugin = tempfile::tempdir().expect("a folder");
    let root = plugin.path();
    let limits = Limits {
        files: 50,
        ..Limits::default()
    };
    for index in 0..60 {
        write(root, &format!("src/f{index:02}.ts"), b"export {};\n");
    }
    let problems = read_folder(root, &limits).expect_err("refused");
    assert_eq!(places(&problems), ["[plugin.too-big]"]);
    // Files of another kind count too, up to MAX_ENTRIES: a folder of a plugin is no archive.
    let many = tempfile::tempdir().expect("a folder");
    for index in 0..=MAX_ENTRIES {
        write(many.path(), &format!("f{index}.png"), b"");
    }
    let problems = read_folder(many.path(), &Limits::default()).expect_err("refused");
    assert_eq!(places(&problems), ["[plugin.too-big]"]);
    // A big file is refused by its size, before it is read.
    let big = tempfile::tempdir().expect("a folder");
    let file = fs::File::create(big.path().join("main.ts")).expect("a file");
    file.set_len(64 << 20).expect("64 MiB without writing them");
    let problems = read_folder(big.path(), &Limits::default()).expect_err("refused");
    assert_eq!(places(&problems), ["main.ts [plugin.too-big]"]);
}

#[test]
fn pl16_a_file_that_is_not_utf8_is_refused_at_its_place() {
    let plugin = tempfile::tempdir().expect("a folder");
    write(
        plugin.path(),
        "src/main.ts",
        b"const a = 1;\nconst b = \"\xd1\x91\xff\";\n",
    );
    let problems = read_folder(plugin.path(), &Limits::default()).expect_err("refused");
    assert_eq!(places(&problems), ["src/main.ts:2:13 [plugin.not-text]"]);
    // The next conversion works.
    write(
        plugin.path(),
        "src/main.ts",
        b"export const a: number = 1;\n",
    );
    assert!(
        block_on(converter().convert_folder(
            plugin.path().to_owned(),
            "src/main.ts".to_owned(),
            Limits::default()
        ))
        .is_ok()
    );
}

#[test]
fn pl1_hidden_folders_and_the_frozen_plugin_are_not_read() {
    let plugin = tempfile::tempdir().expect("a folder");
    let root = plugin.path();
    write(root, "src/main.ts", b"export {};\n");
    write(root, ".git/x.ts", b"!");
    write(root, "frozen/src/main.ts", b"!");
    write(root, "src/frozen/main.ts", b"export {};\n");
    write(root, "README.md", b"# acme");
    let files = read_folder(root, &Limits::default()).expect("read");
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["src/frozen/main.ts", "src/main.ts"]
    );
}
