//! The service with a fetcher that the test plays and archives that the test builds.

use std::{
    collections::BTreeMap,
    future::Future,
    path::{Path, PathBuf},
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Waker},
};

use tar::EntryType;

use super::*;
use crate::{
    api::downloads::{Download, DownloadContent},
    point::TrustLevel,
    testing::{eventually, plugin, wait},
};

const URL: &str = "https://registry.example.org/@scope/server/-/server-7.0.2.tgz";

/// Serves bytes at addresses; counts what it was asked.
#[derive(Default)]
struct Offer {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    asked: AtomicUsize,
}

impl Fetch for Offer {
    fn fetch(&self, url: &str, file: &Path, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let files = self.files.lock().unwrap();
        let bytes = files
            .get(url)
            .ok_or("curl: (22) The requested URL returned error: 404")?;
        fs::write(file, bytes).map_err(|error| error.to_string())
    }
}

/// Never ends by itself.
#[derive(Default)]
struct Hang {
    started: AtomicBool,
    saw_cancel: AtomicBool,
}

impl Fetch for Hang {
    fn fetch(&self, _url: &str, file: &Path, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        fs::write(file, b"part of it").unwrap();
        self.started.store(true, Ordering::SeqCst);
        while !cancelled() {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.saw_cancel.store(true, Ordering::SeqCst);
        Err("the download was cancelled".into())
    }
}

struct Fixture {
    registry: Registry,
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "webcyclone-downloads-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self {
            registry: Registry::new(),
            dir,
        }
    }

    fn downloads(&self) -> PathBuf {
        self.dir.join("data/downloads")
    }

    /// Registers the download of `bytes`, with their checksum unless another is given.
    fn contribute(&self, id: &str, content: DownloadContent, sha512: &str) {
        let download = Download {
            id: id.into(),
            url: URL.into(),
            sha512: sha512.into(),
            content,
        };
        let plugin = plugin(id.split('.').next().unwrap(), vec![download.into()]);
        self.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }

    fn service(&self, fetcher: Arc<dyn Fetch>) -> NetworkDownloads {
        NetworkDownloads::new(self.registry.clone(), Some(self.downloads()), fetcher)
    }

    /// What is in the directory of the downloads, without the ones that are complete.
    fn leftovers(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.downloads()) else {
            return Vec::new();
        };
        let names = entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with('.')).collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn checksum(bytes: &[u8]) -> String {
    to_base64(&Sha512::digest(bytes))
}

/// A `.tar.gz` of files with their modes, the way npm packs them.
fn archive(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, bytes, mode) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(*mode);
        header.set_entry_type(EntryType::Regular);
        builder.append_data(&mut header, path, *bytes).unwrap();
    }
    gzip(&builder.into_inner().unwrap())
}

/// One entry whose name and link the archive has as they are: what a careful writer refuses to make.
fn raw_archive(entries: &[(&[u8], EntryType, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, kind, link) in entries {
        let mut header = tar::Header::new_old();
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.as_old_mut().linkname[..link.len()].copy_from_slice(link);
        header.set_entry_type(*kind);
        let data: &[u8] = if *kind == EntryType::Regular {
            b"evil"
        } else {
            b""
        };
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append(&header, data).unwrap();
    }
    gzip(&builder.into_inner().unwrap())
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn offer(bytes: Vec<u8>) -> Arc<Offer> {
    let offer = Arc::new(Offer::default());
    offer.files.lock().unwrap().insert(URL.into(), bytes);
    offer
}

fn package() -> Vec<u8> {
    archive(&[
        ("package/package.json", b"{\"version\": \"7.0.2\"}", 0o644),
        ("package/lib/tsc", b"#!/bin/sh\necho server\n", 0o755),
        ("package/lib/lib.d.ts", "// кириллица 😀".as_bytes(), 0o644),
    ])
}

#[test]
fn sec3_a_download_is_checked_and_unpacked_into_the_data_directory() {
    let f = Fixture::new("unpacked");
    let bytes = package();
    f.contribute("a.package", DownloadContent::TarGz, &checksum(&bytes));
    let downloads = f.service(offer(bytes));
    assert_eq!(wait(downloads.find("a.package".into())).unwrap(), None);

    let directory = PathBuf::from(wait(downloads.fetch("a.package".into())).unwrap());
    assert!(
        directory.starts_with(f.downloads()),
        "{}",
        directory.display()
    );
    let name = directory
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with("server-7.0.2.tgz-"), "{name}");
    let read = |path: &str| fs::read_to_string(directory.join(path)).unwrap();
    assert_eq!(read("package/lib/lib.d.ts"), "// кириллица 😀");
    assert_eq!(read("package/package.json"), "{\"version\": \"7.0.2\"}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &str| {
            fs::metadata(directory.join(path))
                .unwrap()
                .permissions()
                .mode()
        };
        assert_eq!(mode("package/lib/tsc") & 0o777, 0o755);
        assert_eq!(mode("package/lib/lib.d.ts") & 0o777, 0o644);
    }
    let found = wait(downloads.find("a.package".into())).unwrap();
    assert_eq!(found.as_deref(), Some(directory.to_str().unwrap()));
    assert_eq!(f.leftovers(), Vec::<String>::new());
}

#[test]
fn sec3_what_was_downloaded_is_used_again_without_the_network() {
    let f = Fixture::new("again");
    let bytes = package();
    f.contribute("a.package", DownloadContent::TarGz, &checksum(&bytes));
    let fetcher = offer(bytes);
    let first = wait(f.service(fetcher.clone()).fetch("a.package".into())).unwrap();
    // The next start of the application.
    let downloads = f.service(fetcher.clone());
    let found = wait(downloads.find("a.package".into())).unwrap();
    assert_eq!(found.as_deref(), Some(first.as_str()));
    assert_eq!(wait(downloads.fetch("a.package".into())).unwrap(), first);
    assert_eq!(fetcher.asked.load(Ordering::SeqCst), 1);
}

#[test]
fn sec3_a_file_with_another_checksum_is_neither_unpacked_nor_kept() {
    let f = Fixture::new("checksum");
    let expected = checksum(b"the file the plugin was made for");
    f.contribute("a.package", DownloadContent::TarGz, &expected);
    let downloads = f.service(offer(package()));
    let error = wait(downloads.fetch("a.package".into())).unwrap_err();
    assert_eq!(error.code, "downloads.checksum", "{error}");
    assert!(error.message.contains(&checksum(&package())), "{error}");
    assert!(error.expected.contains(&expected), "{error}");
    assert_eq!(wait(downloads.find("a.package".into())).unwrap(), None);
    let entries = fs::read_dir(f.downloads()).unwrap().count();
    assert_eq!(entries, 0, "nothing is kept");
}

#[test]
fn sec3_an_archive_does_not_write_outside_of_its_directory() {
    let regular = EntryType::Regular;
    let cases: [(&str, Vec<u8>); 7] = [
        ("parent", raw_archive(&[(b"../evil", regular, b"")])),
        (
            "deeper",
            raw_archive(&[(b"package/../../evil", regular, b"")]),
        ),
        (
            "absolute",
            raw_archive(&[(b"/tmp/webcyclone-evil", regular, b"")]),
        ),
        (
            "symbolic link",
            raw_archive(&[(b"package/link", EntryType::Symlink, b"/tmp")]),
        ),
        (
            "through a link",
            raw_archive(&[
                (b"link", EntryType::Symlink, b".."),
                (b"link/evil", regular, b""),
            ]),
        ),
        (
            "hard link",
            raw_archive(&[(b"package/hard", EntryType::Link, b"/etc/hosts")]),
        ),
        (
            "pipe",
            raw_archive(&[(b"package/pipe", EntryType::Fifo, b"")]),
        ),
    ];
    for (case, bytes) in cases {
        let f = Fixture::new(&format!("outside-{}", case.replace(' ', "-")));
        f.contribute("a.package", DownloadContent::TarGz, &checksum(&bytes));
        let error = wait(f.service(offer(bytes)).fetch("a.package".into())).unwrap_err();
        assert_eq!(error.code, "downloads.failed", "{case}: {error}");
        assert!(
            error.message.contains("cannot be unpacked"),
            "{case}: {error}"
        );
        let entries = fs::read_dir(f.downloads()).unwrap().count();
        assert_eq!(entries, 0, "{case}: nothing is left");
        assert!(!f.dir.join("data/evil").exists(), "{case}");
        assert!(!f.dir.join("evil").exists(), "{case}");
    }
    assert!(!Path::new("/tmp/webcyclone-evil").exists());
}

#[test]
fn sec3_a_file_stays_as_it_is() {
    let f = Fixture::new("file");
    let bytes = "не архив 😀".as_bytes().to_vec();
    f.contribute("a.file", DownloadContent::File, &checksum(&bytes));
    let directory = wait(f.service(offer(bytes.clone())).fetch("a.file".into())).unwrap();
    let file = Path::new(&directory).join("server-7.0.2.tgz");
    assert_eq!(fs::read(file).unwrap(), bytes);
}

#[test]
fn sec3_a_download_that_is_dropped_stops_and_leaves_nothing() {
    let f = Fixture::new("dropped");
    f.contribute("a.package", DownloadContent::TarGz, &checksum(b"x"));
    let hang = Arc::new(Hang::default());
    let downloads = f.service(hang.clone());
    {
        let mut fetching = pin!(downloads.fetch("a.package".into()));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(fetching.as_mut().poll(&mut cx).is_pending());
        eventually(|| hang.started.load(Ordering::SeqCst));
        assert_eq!(
            f.leftovers().len(),
            1,
            "the part is in a directory of its own"
        );
    }
    eventually(|| hang.saw_cancel.load(Ordering::SeqCst));
    eventually(|| f.leftovers().is_empty());
}

#[test]
fn sec3_two_calls_download_once() {
    let f = Fixture::new("twice");
    let bytes = package();
    f.contribute("a.package", DownloadContent::TarGz, &checksum(&bytes));
    let fetcher = offer(bytes);
    let downloads = f.service(fetcher.clone());
    let calls: Vec<_> = (0..4)
        .map(|_| {
            let downloads = downloads.clone();
            std::thread::spawn(move || wait(downloads.fetch("a.package".into())))
        })
        .collect();
    let results: Vec<_> = calls
        .into_iter()
        .map(|call| call.join().unwrap().unwrap())
        .collect();
    assert!(
        results.iter().all(|result| *result == results[0]),
        "{results:?}"
    );
    assert_eq!(fetcher.asked.load(Ordering::SeqCst), 1);
}

#[test]
fn ag6_a_download_says_why_it_failed() {
    let f = Fixture::new("failed");
    f.contribute("a.package", DownloadContent::TarGz, &checksum(b"x"));
    let error = wait(
        f.service(Arc::new(Offer::default()))
            .fetch("a.package".into()),
    )
    .unwrap_err();
    assert_eq!(error.code, "downloads.failed");
    assert!(error.message.contains("404"), "{error}");
    assert!(error.place.contains(URL), "{error}");

    let error = wait(
        f.service(Arc::new(Offer::default()))
            .fetch("a.other".into()),
    )
    .unwrap_err();
    assert_eq!(error.code, "downloads.unknown");
    let error = wait(f.service(Arc::new(Offer::default())).find("a.other".into())).unwrap_err();
    assert_eq!(error.code, "downloads.unknown");

    // A fetcher that cannot fetch says so at once.
    struct Offline;
    impl Fetch for Offline {
        fn fetch(&self, _: &str, _: &Path, _: &dyn Fn() -> bool) -> Result<(), String> {
            unreachable!("no thread is started")
        }
        fn refuses(&self, _url: &str) -> Option<String> {
            Some("offline".into())
        }
    }
    let error = wait(f.service(Arc::new(Offline)).fetch("a.package".into())).unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("downloads.failed", "offline")
    );

    let homeless = NetworkDownloads::new(f.registry.clone(), None, Arc::new(Offer::default()));
    for error in [
        wait(homeless.fetch("a.package".into())).unwrap_err(),
        wait(homeless.find("a.package".into())).unwrap_err(),
    ] {
        assert_eq!(error.code, "downloads.failed");
        assert!(error.message.contains("no directory"), "{error}");
    }
}

#[test]
fn sec3_the_checksum_is_the_one_npm_writes() {
    assert_eq!(
        checksum(b"abc"),
        "3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9RU1EI2Q86A4qmslPpUyknw=="
    );
    for (bytes, text) in [
        (&b"ab"[..], "YWI="),
        (b"a", "YQ=="),
        (&[255, 254, 253, 0], "//79AA=="),
    ] {
        assert_eq!(to_base64(bytes), text);
        assert_eq!(from_base64(text).as_deref(), Some(bytes));
    }
    assert_eq!(from_base64("not base64!"), None);
}

#[test]
fn sec3_curl_takes_only_https_also_after_a_redirect() {
    let arguments = Curl::arguments(URL, Path::new("/data/download"));
    let arguments: Vec<_> = arguments
        .iter()
        .map(|argument| argument.to_str().unwrap())
        .collect();
    let after = |name: &str| {
        let index = arguments.iter().position(|argument| *argument == name);
        arguments[index.unwrap_or_else(|| panic!("{name} in {arguments:?}")) + 1]
    };
    assert_eq!(after("--proto"), "=https");
    assert_eq!(after("--proto-redir"), "=https");
    assert_eq!(after("--output"), "/data/download");
    assert!(arguments.contains(&"--fail"));
    assert_eq!(arguments.last(), Some(&URL));
}

#[test]
fn sec3_the_name_of_a_download_is_safe_for_every_file_system() {
    for (url, name) in [
        (URL, "server-7.0.2.tgz"),
        ("https://example.org/a/b.tgz?x=1#y", "b.tgz"),
        ("https://example.org/", "download"),
        ("https://example.org/..", "download"),
        ("https://example.org/C:\\évil:name.tgz", "Cvilname.tgz"),
    ] {
        assert_eq!(file_name(url), name, "{url}");
    }
}
