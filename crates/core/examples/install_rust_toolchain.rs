//! Installs the toolchain of Rust of this build the way the application does (docs/decisions/0127) — the service
//! `downloads`, the sha512 of the application, the layout by the manifests, the name of the root when it is complete —
//! into a data directory of its own: for `scripts/ci.sh`, whose tests of the builds of ports need a real toolchain
//! (`WEBCYCLONE_TEST_RUST_TOOLCHAIN`), and for the measures of an install. Nothing of the person is touched.
//!
//!   install_rust_toolchain <data directory> [--from <directory of the archives>]
//!
//! `--from`: the archives are taken from that directory instead of the network (their sha512 is compared all the
//! same). The last line printed is the root of the toolchain; the one before, how long the install took.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use futures_lite::future::block_on;
use webcyclone_core::{Curl, Fetch, rust_toolchain::RustToolchain, testing::ThreadRuntime};

/// Copies the archive of the address from a directory.
struct FromDirectory(PathBuf);

impl Fetch for FromDirectory {
    fn fetch(&self, url: &str, file: &Path, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        let name = url.rsplit('/').next().unwrap_or_default();
        std::fs::copy(self.0.join(name), file)
            .map(|_| ())
            .map_err(|error| format!("{name}: {error}"))
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let usage =
        "usage: install_rust_toolchain <data directory> [--from <directory of the archives>]";
    let data = PathBuf::from(arguments.next().expect(usage));
    let fetch: Arc<dyn Fetch> = match (arguments.next().as_deref(), arguments.next()) {
        (Some("--from"), Some(from)) => Arc::new(FromDirectory(PathBuf::from(from))),
        (None, None) => Arc::new(Curl::new(None)),
        _ => panic!("{usage}"),
    };
    std::fs::create_dir_all(&data).expect("the data directory");
    let data = data.canonicalize().expect("the data directory");
    let toolchain = RustToolchain::new(Some(&data), fetch, None, Arc::new(ThreadRuntime));
    toolchain.read_now();
    let started = Instant::now();
    // As the person of this computer, who runs this example: the answer of the window.
    let written = toolchain.allowed_by_person();
    // The network may take minutes: no limit of a test here.
    let installed = block_on(toolchain.installed());
    block_on(written).expect("the answer is written");
    match installed {
        Ok(root) => {
            println!("installed in {:.2} s", started.elapsed().as_secs_f64());
            println!("{}", root.display());
        }
        Err(error) => {
            eprintln!("not installed: {error:?}");
            std::process::exit(1);
        }
    }
}
