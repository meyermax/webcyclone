//! Where the TypeScript language server binary lives.
//!
//! Stage 0 uses the native `tsc --lsp --stdio` of `typescript@7.0.2`,
//! downloaded and checksum-verified by `scripts/fetch-ts-lsp.sh`. Nothing here
//! touches the disk: whether the binary exists is found out when the client
//! spawns it, in the background.

use std::path::{Path, PathBuf};

use super::client::ServerCommand;

/// Overrides the server binary. `off` disables the language server, for
/// measurements without it.
pub const ENV_OVERRIDE: &str = "WEBCYCLONE_TS_LSP";

/// Relative to the user's home directory; must match `scripts/fetch-ts-lsp.sh`.
const INSTALL_PATH: &str = "Library/Caches/webcyclone-stage0/ts-lsp/node_modules/@typescript/typescript-darwin-arm64/lib/tsc";

/// The server to run according to the environment, or `None` when it is
/// switched off or there is no home directory to look in.
pub fn command_from_env() -> Option<ServerCommand> {
    resolve(
        std::env::var_os(ENV_OVERRIDE).map(PathBuf::from).as_deref(),
        std::env::var_os("HOME").map(PathBuf::from).as_deref(),
    )
}

fn resolve(override_path: Option<&Path>, home: Option<&Path>) -> Option<ServerCommand> {
    let program = match override_path {
        Some(path) if path == Path::new("off") => return None,
        Some(path) if !path.as_os_str().is_empty() => path.to_path_buf(),
        _ => home?.join(INSTALL_PATH),
    };
    Some(ServerCommand {
        program,
        args: vec!["--lsp".into(), "--stdio".into()],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_2_server_binary_defaults_to_the_fetch_script_location() {
        let command = resolve(None, Some(Path::new("/Users/dev"))).unwrap();
        assert_eq!(
            command.program,
            PathBuf::from(
                "/Users/dev/Library/Caches/webcyclone-stage0/ts-lsp/node_modules/@typescript/typescript-darwin-arm64/lib/tsc"
            )
        );
        assert_eq!(command.args, ["--lsp", "--stdio"]);
        // An empty override means "not set".
        assert_eq!(
            resolve(Some(Path::new("")), Some(Path::new("/Users/dev"))),
            Some(command)
        );
    }

    #[test]
    fn nav_2_server_binary_can_be_overridden_or_switched_off() {
        let command = resolve(Some(Path::new("/opt/ts/tsc")), None).unwrap();
        assert_eq!(command.program, PathBuf::from("/opt/ts/tsc"));
        assert_eq!(
            resolve(Some(Path::new("off")), Some(Path::new("/Users/dev"))),
            None
        );
        assert_eq!(resolve(None, None), None);
    }

    /// SEC-3: the fetch script refuses a file whose sha512 differs from the pinned one.
    #[test]
    fn sec_3_fetch_script_verifies_sha512_in_npm_integrity_format() {
        // base64(sha512("webcyclone\n")), computed with shasum outside the script.
        const EXPECTED: &str = "r58dv1Vq9UH+d3Q3OiCdsPk0mn446o8Vlx5mO0ygnwA/gbzf1lQLvRKu0hLSe/WEMnzi7y+ZYztcc4qA0HiHXg==";
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/fetch-ts-lsp.sh");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("package.tgz");
        let verify = |sha512: &str| {
            std::process::Command::new("sh")
                .arg(&script)
                .args(["--verify", file.to_str().unwrap(), sha512])
                .output()
                .expect("run fetch-ts-lsp.sh")
        };

        std::fs::write(&file, "webcyclone\n").unwrap();
        let good = verify(EXPECTED);
        assert!(
            good.status.success(),
            "{}",
            String::from_utf8_lossy(&good.stderr)
        );

        // One changed byte in the file, or a different pinned value.
        std::fs::write(&file, "webcyclonE\n").unwrap();
        let tampered = verify(EXPECTED);
        assert!(!tampered.status.success());
        assert!(String::from_utf8_lossy(&tampered.stderr).contains("sha512 mismatch"));
        std::fs::write(&file, "webcyclone\n").unwrap();
        assert!(!verify("AAAA").status.success());
    }

    #[test]
    fn sec_3_fetch_script_pins_the_registry_and_both_packages() {
        let script = include_str!("../../scripts/fetch-ts-lsp.sh");
        for pinned in [
            "https://registry.npmjs.org",
            "typescript-$VERSION.tgz",
            "typescript-darwin-arm64-$VERSION.tgz",
            "VERSION=\"7.0.2\"",
            // dist.integrity of typescript@7.0.2 and of its darwin-arm64 binary package.
            "8FYau96o3NKOhbjKi/qNvG/W5jhzxkbdm5sj9AbZ/5T5sWqn3hJgLfGx27sRKZWTvyzCP8dLRBTf5tBTSRVUNA==",
            "gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA==",
        ] {
            assert!(script.contains(pinned), "fetch-ts-lsp.sh lost {pinned}");
        }
        // npm on a developer machine may point at a private mirror: the
        // script never runs it, comments aside.
        let runs_npm = script
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .any(|line| {
                line.split_whitespace()
                    .any(|word| word == "npm" || word == "npx")
            });
        assert!(!runs_npm, "packages must not be installed through npm");
    }

    #[test]
    fn nav_2_install_path_matches_the_fetch_script() {
        let script = include_str!("../../scripts/fetch-ts-lsp.sh");
        // The script composes the same path from these pieces.
        for piece in [
            "Library/Caches/webcyclone-stage0/ts-lsp",
            "node_modules/@typescript/typescript-darwin-arm64",
            "lib/tsc",
        ] {
            assert!(
                script.contains(piece),
                "fetch-ts-lsp.sh no longer mentions {piece}"
            );
            assert!(INSTALL_PATH.contains(piece));
        }
    }
}
