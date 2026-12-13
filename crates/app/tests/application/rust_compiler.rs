//! The question about the compiler of Rust that the ports of plugins are built with (AG-13, AG-5,
//! docs/decisions/0127), in the running application: something needs it, the window shows a notification and asks
//! nothing by itself; the question says what is downloaded, how much and where; no face of the control API shows it or
//! answers it; "Don't Download" downloads nothing; "Download" remembers the answer and begins the download, whose
//! failure the person is told.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use serde_json::json;
use webcyclone_app::{
    DOWNLOAD_RUST_COMPILER, RUST_COMPILER_DETAIL_ID, RUST_COMPILER_DOWNLOAD_ID,
    RUST_COMPILER_NEEDED, RUST_COMPILER_QUESTION_ID,
};
use webcyclone_core::{
    Paths,
    rust_toolchain::{CONSENT_FILE, ToolchainState},
};

use crate::{
    control_actions::cache,
    faces::Faces,
    support::{Profile, Running},
};

/// Counts the downloads it is asked for and gives none: the tests do not use the network.
#[derive(Default)]
struct Counting(AtomicUsize);

impl webcyclone_core::Fetch for Counting {
    fn fetch(&self, url: &str, _file: &Path, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(format!(
            "the tests of the application do not download {url}"
        ))
    }
}

fn notified(running: &Running) -> bool {
    let shown = running.app.services.notifications.shown("en");
    shown.iter().any(|shown| shown.id == RUST_COMPILER_NEEDED)
}

fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..2000 {
        if done(running) {
            return;
        }
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("not in time: {what}");
}

impl Running {
    /// The question and its text, if it is open.
    fn rust_compiler_question(&self) -> Option<(String, String)> {
        self.update(|window, _| {
            let question = window.try_find(RUST_COMPILER_QUESTION_ID)?;
            let question = question.label().unwrap_or_default().to_owned();
            let detail = window.try_find(RUST_COMPILER_DETAIL_ID)?;
            Some((question, detail.label().unwrap_or_default().to_owned()))
        })
    }
}

/// AG-13, AG-5: only a person allows the download of the compiler of Rust, in the window.
#[gpui_kit::test]
fn ag13_ag5_only_a_person_allows_the_download_of_the_rust_compiler(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let counting = Arc::new(Counting::default());
    let mut startup = profile.startup();
    startup.fetch = counting.clone();
    startup.plugins.cache = Some(cache());
    let data = startup.paths.as_ref().unwrap().data_dir().to_owned();
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    let faces = Faces::start(&profile, &running);
    let toolchain = running.app.rust_toolchain.clone();
    assert!(
        !notified(&running),
        "nothing asks before something needs it"
    );

    // A build needs the compiler: it is missing, and the window is asked to ask.
    let error = toolchain.require().unwrap_err();
    assert_eq!(error.code, "port.toolchain-missing", "{error:?}");
    settle_until(&running, "the notification", notified);
    assert_eq!(
        running.rust_compiler_question(),
        None,
        "it does not jump up by itself"
    );

    // No face of the API shows the question; nothing it calls answers it.
    let refused = faces.refused(
        "commands.execute",
        json!({"command": DOWNLOAD_RUST_COMPILER, "arguments": {}}),
    );
    assert_eq!(refused.code, "control.person-only", "{refused:?}");
    running.settle();
    assert_eq!(running.rust_compiler_question(), None);
    assert!(toolchain.is_asking());

    // The person: the button of the notification shows the question — what, how much, where.
    running.execute(DOWNLOAD_RUST_COMPILER, Vec::new());
    let (question, detail) = running.rust_compiler_question().expect("the question");
    assert_eq!(question, "Download the Rust compiler 1.100.0?");
    let place = data.join("toolchains/rust-1.100.0-aarch64-apple-darwin");
    for said in [
        "138 MB",
        "static.rust-lang.org",
        "rustc-1.100.0-aarch64-apple-darwin.tar.gz",
        "cargo-1.100.0-aarch64-apple-darwin.tar.gz",
        "rust-std-1.100.0-wasm32-wasip2.tar.gz",
        "432 MB",
        &place.display().to_string(),
    ] {
        assert!(detail.contains(said), "{said}: {detail}");
    }
    // No key typed while the question appears downloads: Return and Escape close it without an answer, the
    // notification stays.
    for keys in ["space", "a b c", "escape", "enter"] {
        if running.rust_compiler_question().is_none() {
            running.execute(DOWNLOAD_RUST_COMPILER, Vec::new());
        }
        running.press(keys);
        assert_eq!(toolchain.known_state(), ToolchainState::Missing, "{keys}");
        assert_eq!(counting.0.load(Ordering::SeqCst), 0, "{keys}");
    }
    if running.rust_compiler_question().is_some() {
        running.press("escape");
    }
    assert!(
        notified(&running),
        "closed without an answer, it still asks"
    );
    // "Don't Download", the first Tab: the notification goes, nothing is downloaded.
    running.execute(DOWNLOAD_RUST_COMPILER, Vec::new());
    running.press("tab space");
    settle_until(&running, "Don't Download is an answer", |running| {
        !notified(running)
    });
    std::thread::sleep(Duration::from_millis(100));
    running.settle();
    assert_eq!(
        counting.0.load(Ordering::SeqCst),
        0,
        "something was downloaded"
    );
    assert!(!data.join(CONSENT_FILE).exists(), "an answer was written");
    assert!(!data.join("toolchains").exists());

    // The next need asks again; "Download": remembered, the download begins — and fails here, without the network.
    assert!(toolchain.require().is_err());
    settle_until(&running, "asked again", notified);
    running.execute(DOWNLOAD_RUST_COMPILER, Vec::new());
    running.update(|window, cx| window.click(RUST_COMPILER_DOWNLOAD_ID, cx));
    settle_until(&running, "the download began and ended", |_| {
        counting.0.load(Ordering::SeqCst) > 0 && toolchain.known_state() == ToolchainState::Missing
    });
    settle_until(&running, "the answer is written", |_| {
        std::fs::read_to_string(data.join(CONSENT_FILE))
            .is_ok_and(|text| text.contains("rust-1.100.0-aarch64-apple-darwin"))
    });
    assert!(!notified(&running), "answered");
    let failed = toolchain.failed().expect("the download failed");
    assert_eq!(failed.code, "downloads.failed", "{failed:?}");
    assert!(
        Paths::new(profile.settings().parent().unwrap())
            .data_dir()
            .join(CONSENT_FILE)
            .is_file()
    );
}
