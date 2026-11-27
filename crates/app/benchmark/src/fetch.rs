//! Archives that the benchmark downloads once and keeps unpacked: the reference project and the language
//! server (`docs/decisions/0034`). `curl`, `shasum` and `tar` of the system do the work, as `curl` does for
//! the application (docs/decisions/0025): the benchmark has no dependencies.
//!
//! A directory that is there is complete and checked: it appears by a rename of what was unpacked after the
//! sum matched. Nothing about the user or the project goes into the requests: `curl` sends its own name.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
};

use crate::language_server::{Package, from_base64};

/// The sum the archive must have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sum {
    /// Hexadecimal.
    Sha256(String),
    /// Base64, as the registry of npm gives it.
    Sha512(String),
}

/// What to download and what of it to keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    pub url: String,
    pub sum: Sum,
    /// The one directory at the top of the archive that becomes the place, as `TypeScript-<commit>` of
    /// GitHub; `None` to keep the whole archive, as the package of npm with its `package/`.
    pub top: Option<String>,
}

/// Downloads the archive into `place`, unless it is there. Says what it does: it takes a while.
pub fn fetch(archive: &Archive, place: &Path, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    if place.is_dir() {
        return Ok(());
    }
    let parent = place
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", place.display()))?;
    let name = place
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot make {}: {error}", parent.display()))?;
    remove_partial(parent, &name);
    let partial = parent.join(format!(".partial-{name}-{}", process::id()));
    let _partial = RemoveOnDrop(partial.clone());
    fs::create_dir(&partial)
        .map_err(|error| format!("cannot make {}: {error}", partial.display()))?;

    say(&format!("downloading {}", archive.url));
    let file = partial.join("archive");
    download(&archive.url, &file, parent)?;
    check_sum(&file, &archive.sum, &archive.url)?;

    say(&format!("unpacking it into {}", place.display()));
    let content = partial.join("content");
    fs::create_dir(&content)
        .map_err(|error| format!("cannot make {}: {error}", content.display()))?;
    let unpacked = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(&file)
        .arg("-C")
        .arg(&content)
        .output()
        .map_err(|error| format!("cannot run tar: {error}"))?;
    if !unpacked.status.success() {
        let errors = String::from_utf8_lossy(&unpacked.stderr);
        return Err(format!("cannot unpack {}: {}", archive.url, errors.trim()));
    }
    let kept = match &archive.top {
        Some(top) => content.join(top),
        None => content,
    };
    if !kept.is_dir() {
        return Err(format!(
            "the archive {} has no {}",
            archive.url,
            archive.top.as_deref().unwrap_or("content")
        ));
    }
    fs::rename(&kept, place)
        .map_err(|error| format!("cannot move it to {}: {error}", place.display()))
}

/// The language server the plugin `lsp` would download, in the layout of the downloads of the application:
/// the directory that the files of the user of the benchmark link to as `downloads`.
pub fn language_server(cache: &Path, say: &mut dyn FnMut(&str)) -> Result<PathBuf, String> {
    let package = Package::of_this_machine().ok_or(
        "TypeScript has no language server for this machine: the benchmark works on macOS only",
    )?;
    let downloads = cache.join("downloads");
    let archive = Archive {
        url: package.url(),
        sum: Sum::Sha512(package.sha512.into()),
        top: None,
    };
    let place = downloads.join(package.directory());
    fetch(&archive, &place, say)?;
    if !place.join(Package::PROGRAM).is_file() {
        return Err(format!(
            "{} has no {}: remove the directory, the next run downloads it again",
            place.display(),
            Package::PROGRAM
        ));
    }
    Ok(downloads)
}

fn download(url: &str, file: &Path, cache: &Path) -> Result<(), String> {
    let output = Command::new("/usr/bin/curl")
        .args(["--silent", "--show-error", "--fail", "--location"])
        .args(["--proto", "=https,file", "--proto-redir", "=https"])
        .args(["--connect-timeout", "20", "--max-time", "900"])
        .arg("--output")
        .arg(file)
        .arg(url)
        .output()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    Err(format!(
        "cannot download {url} ({}): the benchmark needs the network once, then it takes what is kept in {}",
        errors.trim(),
        cache.display()
    ))
}

fn check_sum(file: &Path, sum: &Sum, url: &str) -> Result<(), String> {
    let (bits, expected, name) = match sum {
        Sum::Sha256(hex) => ("256", hex.to_ascii_lowercase(), "sha256"),
        Sum::Sha512(base64) => {
            let bytes = from_base64(base64).ok_or_else(|| format!("{base64} is not base64"))?;
            let hex = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            ("512", hex, "sha512")
        }
    };
    let output = Command::new("/usr/bin/shasum")
        .args(["--algorithm", bits, "--binary"])
        .arg(file)
        .output()
        .map_err(|error| format!("cannot run shasum: {error}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let actual = text.split_whitespace().next().unwrap_or_default();
    if !output.status.success() || actual.is_empty() {
        let errors = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "cannot count the sum of {}: {}",
            file.display(),
            errors.trim()
        ));
    }
    if actual != expected {
        return Err(format!(
            "the archive {url} has the {name} {actual}, the pinned one is {expected}: it is not the pinned \
             version, nothing is kept"
        ));
    }
    Ok(())
}

/// What a run that was stopped left.
fn remove_partial(parent: &Path, name: &str) {
    let prefix = format!(".partial-{name}-");
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small archive like the ones of GitHub: one directory at the top. And its sum.
    fn archive(directory: &Path) -> (String, String) {
        let source = directory.join("source");
        fs::create_dir_all(source.join("project-1/src")).unwrap();
        fs::write(source.join("project-1/src/a.ts"), "export const a = 1;\n").unwrap();
        let file = directory.join("project.tar.gz");
        let packed = Command::new("/usr/bin/tar")
            .arg("-czf")
            .arg(&file)
            .arg("-C")
            .arg(&source)
            .arg("project-1")
            .status()
            .unwrap();
        assert!(packed.success());
        let sum = Command::new("/usr/bin/shasum")
            .args(["-a", "256"])
            .arg(&file)
            .output()
            .unwrap();
        let sum = String::from_utf8(sum.stdout).unwrap();
        let url = format!("file://{}", file.display());
        (url, sum.split_whitespace().next().unwrap().to_owned())
    }

    fn files(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn qa1_an_archive_is_downloaded_checked_and_kept_unpacked() {
        let directory = tempfile::tempdir().unwrap();
        let (url, sum) = archive(directory.path());
        let cache = directory.path().join("cache");
        let place = cache.join("project-1.0");
        let pinned = Archive {
            url,
            sum: Sum::Sha256(sum),
            top: Some("project-1".into()),
        };
        let mut said = Vec::new();
        fetch(&pinned, &place, &mut |what| said.push(what.to_owned())).unwrap();
        let text = fs::read_to_string(place.join("src/a.ts")).unwrap();
        assert_eq!(text, "export const a = 1;\n");
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(files(&cache), ["project-1.0"], "nothing else is left");

        // The second time it is taken from the cache: the network is not asked.
        let away = Archive {
            url: "https://127.0.0.1:1/project.tar.gz".into(),
            ..pinned.clone()
        };
        let mut said = Vec::new();
        fetch(&away, &place, &mut |what| said.push(what.to_owned())).unwrap();
        assert_eq!(said, Vec::<String>::new());

        // The whole archive, its directory inside.
        let whole = Archive {
            top: None,
            ..pinned
        };
        let place = cache.join("whole");
        fetch(&whole, &place, &mut |_| {}).unwrap();
        assert!(place.join("project-1/src/a.ts").is_file());
    }

    #[test]
    fn qa1_an_archive_with_another_sum_is_not_kept() {
        let directory = tempfile::tempdir().unwrap();
        let (url, sum) = archive(directory.path());
        let cache = directory.path().join("cache");
        let place = cache.join("project-1.0");
        let other = format!("{}0", &sum[..sum.len() - 1]);
        let other = if other == sum {
            format!("{}1", &sum[..sum.len() - 1])
        } else {
            other
        };
        let wrong = Archive {
            url: url.clone(),
            sum: Sum::Sha256(other.clone()),
            top: Some("project-1".into()),
        };
        let error = fetch(&wrong, &place, &mut |_| {}).unwrap_err();
        assert_eq!(
            error,
            format!(
                "the archive {url} has the sha256 {sum}, the pinned one is {other}: it is not the pinned \
                 version, nothing is kept"
            )
        );
        assert!(!place.exists());
        assert_eq!(files(&cache), Vec::<String>::new());

        // The same in base64 of sha512.
        let wrong = Archive {
            sum: Sum::Sha512(
                "gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA=="
                    .into(),
            ),
            ..wrong
        };
        let error = fetch(&wrong, &place, &mut |_| {}).unwrap_err();
        assert!(
            error.contains("has the sha512 ") && error.contains("the pinned one is 828c33"),
            "{error}"
        );
        assert!(!place.exists());

        let missing = Archive {
            top: Some("project-2".into()),
            sum: Sum::Sha256(sum),
            url,
        };
        let error = fetch(&missing, &place, &mut |_| {}).unwrap_err();
        assert!(error.ends_with("has no project-2"), "{error}");
        assert_eq!(files(&cache), Vec::<String>::new());
    }

    /// No network: the error says what is needed and where the result would be kept.
    #[test]
    fn qa1_without_the_network_the_error_says_so() {
        let directory = tempfile::tempdir().unwrap();
        let cache = directory.path().join("cache");
        let away = Archive {
            url: "https://127.0.0.1:1/project.tar.gz".into(),
            sum: Sum::Sha256("00".into()),
            top: None,
        };
        let error = fetch(&away, &cache.join("project"), &mut |_| {}).unwrap_err();
        let expected = format!(
            "the benchmark needs the network once, then it takes what is kept in {}",
            cache.display()
        );
        assert!(
            error.starts_with("cannot download https://127.0.0.1:1/project.tar.gz (curl: (7)")
                && error.ends_with(&expected),
            "{error}"
        );
        assert_eq!(files(&cache), Vec::<String>::new());
    }

    #[test]
    fn qa1_base64_is_decoded_and_what_is_not_base64_is_not() {
        assert_eq!(from_base64(""), Some(vec![]));
        assert_eq!(from_base64("TWFu"), Some(b"Man".to_vec()));
        assert_eq!(from_base64("TWE="), Some(b"Ma".to_vec()));
        assert_eq!(from_base64("TQ=="), Some(b"M".to_vec()));
        assert_eq!(from_base64("+/+/"), Some(vec![0xfb, 0xff, 0xbf]));
        for wrong in ["TWF", "TW=u", "TQ==TWFu", "T===", "TWF*"] {
            assert_eq!(from_base64(wrong), None, "{wrong}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn qa1_the_package_is_the_one_the_plugin_downloads() {
        use crate::language_server::VERSION;

        let package = Package::of_this_machine().unwrap();
        assert_eq!(from_base64(package.sha512).map(|sum| sum.len()), Some(64));
        let url = package.url();
        assert!(
            url.starts_with("https://registry.npmjs.org/@typescript/"),
            "{url}"
        );
        assert!(url.ends_with(&format!("-{VERSION}.tgz")), "{url}");
        let directory = package.directory();
        let (file, hex) = directory.rsplit_once('-').unwrap();
        assert!(url.ends_with(file), "{directory}");
        assert_eq!(hex.len(), 32);
        assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit()), "{hex}");
    }

    /// What a stopped run left is removed by the next one.
    #[test]
    fn qa1_what_a_stopped_download_left_goes_away() {
        let directory = tempfile::tempdir().unwrap();
        let (url, sum) = archive(directory.path());
        let cache = directory.path().join("cache");
        fs::create_dir_all(cache.join(".partial-project-1.0-1/content")).unwrap();
        fs::create_dir_all(cache.join(".partial-other-1")).unwrap();
        let pinned = Archive {
            url,
            sum: Sum::Sha256(sum),
            top: Some("project-1".into()),
        };
        fetch(&pinned, &cache.join("project-1.0"), &mut |_| {}).unwrap();
        assert_eq!(files(&cache), [".partial-other-1", "project-1.0"]);
    }
}
