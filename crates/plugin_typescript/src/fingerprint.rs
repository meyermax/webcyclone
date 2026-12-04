//! The fingerprint of the sources of a plugin (PL-21; docs/plans/stage-4/report-step-1-typescript.md,
//! section 3.3): "the draft differs from the frozen plugin" in the window Plugins, and a freeze of the same
//! fingerprint does nothing. The caller names the files: the modules of [`crate::Converted::order`],
//! `plugin.toml` and the resources of strings.

use sha2::{Digest, Sha256};

/// SHA-256 in lowercase hex of these lines, one per file, in the order of the paths (bytes): the SHA-256 of
/// the content in lowercase hex, two blanks, the path from the folder of the plugin, `\n` — what
/// `shasum -a 256` prints. A shell gets the same:
/// `shasum -a 256 <files> | LC_ALL=C sort -k 2 | shasum -a 256`.
///
/// A path is one of [`crate::Converted`]: no line break is in it.
pub fn fingerprint<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> String {
    let mut lines: Vec<(&str, String)> = files
        .into_iter()
        .map(|(path, content)| (path, hex(&Sha256::digest(content))))
        .collect();
    lines.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut all = Sha256::new();
    for (path, sum) in lines {
        all.update(sum.as_bytes());
        all.update(b"  ");
        all.update(path.as_bytes());
        all.update(b"\n");
    }
    hex(&all.finalize())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl21_the_fingerprint_is_the_one_shasum_gives_and_does_not_depend_on_the_order() {
        let a = fingerprint([
            ("src/main.ts", b"export {};\n".as_slice()),
            ("plugin.toml", b"id = \"acme.x\"\n"),
        ]);
        let b = fingerprint([
            ("plugin.toml", b"id = \"acme.x\"\n".as_slice()),
            ("src/main.ts", b"export {};\n"),
        ]);
        assert_eq!(a, b);
        // printf 'export {};\n' > src/main.ts; printf 'id = "acme.x"\n' > plugin.toml
        // shasum -a 256 src/main.ts plugin.toml | LC_ALL=C sort -k 2 | shasum -a 256
        let lines = format!(
            "{}  plugin.toml\n{}  src/main.ts\n",
            hex(&Sha256::digest(b"id = \"acme.x\"\n")),
            hex(&Sha256::digest(b"export {};\n"))
        );
        assert_eq!(a, hex(&Sha256::digest(lines.as_bytes())));
        let changed = fingerprint([
            ("src/main.ts", b"export {}; \n".as_slice()),
            ("plugin.toml", b"id = \"acme.x\"\n"),
        ]);
        assert_ne!(a, changed);
        let renamed = fingerprint([
            ("src/index.ts", b"export {};\n".as_slice()),
            ("plugin.toml", b"id = \"acme.x\"\n"),
        ]);
        assert_ne!(a, renamed);
    }
}
