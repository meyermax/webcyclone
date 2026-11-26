//! The language server of the benchmark: the version that the plugin `lsp` downloads for a project without
//! TypeScript 7 of its own (docs/decisions/0025), so the benchmark runs what such a user runs. The values are
//! those of `webcyclone_builtin_lsp`, and the directory is the one of `webcyclone_core::NetworkDownloads`:
//! `crates/app/tests/lsp/benchmark.rs` compares them. Only `std` here: that test includes this file, so
//! the tests of this file are in `fetch.rs` and run once.

/// `PINNED` of the plugin.
pub const VERSION: &str = "7.0.2";

/// The name of the platform in the names of the packages of TypeScript and the `dist.integrity` of the
/// package of [`VERSION`] for it, without `sha512-`. The benchmark works on macOS only.
const PACKAGES: [(&str, &str); 2] = [
    (
        "darwin-arm64",
        "gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA==",
    ),
    (
        "darwin-x64",
        "SZ9xZInqApNlNGc9s0W1VSsktYSOe9cFqNOIqmN1Gs8SmkjKZYFt017G4VwPxASInODuAdbTW7sXiFUf893RgA==",
    ),
];

/// The package of this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Package {
    pub platform: &'static str,
    /// Base64, as the registry gives it.
    pub sha512: &'static str,
}

impl Package {
    /// `None` where TypeScript has no package for the benchmark.
    pub fn of_this_machine() -> Option<Self> {
        let platform = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            "darwin-arm64"
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            "darwin-x64"
        } else {
            return None;
        };
        let (_, sha512) = PACKAGES.iter().find(|(name, _)| *name == platform)?;
        Some(Self { platform, sha512 })
    }

    pub fn url(self) -> String {
        let platform = self.platform;
        format!(
            "https://registry.npmjs.org/@typescript/typescript-{platform}/-/typescript-{platform}-{VERSION}.tgz"
        )
    }

    /// The name of its directory among the downloads of the application: the name of the file, then 32
    /// hexadecimal digits of the sum.
    pub fn directory(self) -> String {
        let url = self.url();
        let file = url.rsplit('/').next().unwrap_or_default();
        let digest = from_base64(self.sha512).unwrap_or_default();
        let hex: String = digest
            .iter()
            .take(16)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        format!("{file}-{hex}")
    }

    /// The program, relative to that directory.
    pub const PROGRAM: &str = "package/lib/tsc";
}

/// The bytes of standard base64 with padding; `None` for anything else.
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let value = |byte: u8| -> Option<u32> {
        Some(u32::from(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    };
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut decoded = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let is_last = index + 1 == bytes.len() / 4;
        let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
        if padding > 2 || (padding > 0 && !is_last) {
            return None;
        }
        let mut bits = 0;
        for byte in &chunk[..4 - padding] {
            bits = bits << 6 | value(*byte)?;
        }
        bits <<= 6 * padding;
        let [_, one, two, three] = bits.to_be_bytes();
        decoded.extend_from_slice(&[one, two, three][..3 - padding]);
    }
    Some(decoded)
}
