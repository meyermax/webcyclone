//! Which files have passwords and keys, by their names: nothing of them goes to an agent by itself (L10, L12, L36,
//! docs/decisions/0212). One rule for the core, the control API and the plugins.

/// `path` with `/` between its names, relative or absolute.
pub fn is_secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let ends = [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx"];
    let names = [
        ".npmrc",
        ".netrc",
        ".pgpass",
        ".htpasswd",
        "credentials",
        "secrets",
    ];
    let begins = [
        ".env",
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        "credentials.",
        "secrets.",
    ];
    ends.iter().any(|end| name.ends_with(end))
        || names.contains(&name.as_str())
        || begins.iter().any(|begin| name.starts_with(begin))
}

#[cfg(test)]
mod tests {
    use super::is_secret;

    #[test]
    fn l10_l12_l36_the_files_with_passwords_and_keys() {
        for path in [
            ".env",
            "config/.env.local",
            "keys/server.PEM",
            "/home/a/.ssh/id_rsa",
            "a/credentials",
            "secrets.yaml",
            ".npmrc",
        ] {
            assert!(is_secret(path), "{path}");
        }
        for path in [
            "src/environment.ts",
            "src/keys.ts",
            "docs/secrets-of-rust.md",
            "id.ts",
            "",
        ] {
            assert!(!is_secret(path), "{path}");
        }
    }
}
