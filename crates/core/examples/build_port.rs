//! Builds the sources in Rust of a plugin the way the application does (docs/decisions/0127): the copy, the closed
//! set, `cargo` of the toolchain under the sandbox of the system and the watchdog. For the measures of a build and to
//! try a set before the application has one.
//!
//!   build_port <plugin id> <rust/src of the plugin> <set> <toolchain> <builds directory> [check]
//!
//! Prints whether it passed, how long `cargo` ran, the most memory and processes of its group, the module and its
//! SHA-256, and the messages of the compiler, one a line.

use std::path::Path;

use webcyclone_core::rust_build::{BuildRequest, Mode, Stop, build};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: build_port <plugin id> <sources> <set> <toolchain> <builds> [check]";
    let [plugin, sources, set, toolchain, builds, rest @ ..] = arguments.as_slice() else {
        panic!("{usage}");
    };
    let mode = match rest {
        [] => Mode::Build,
        [check] if check == "check" => Mode::Check,
        _ => panic!("{usage}"),
    };
    let request = BuildRequest::new(
        plugin,
        Path::new(sources),
        Path::new(set),
        Path::new(toolchain),
        Path::new(builds),
        mode,
    );
    match build(&request, &Stop::new()) {
        Ok(built) => {
            println!(
                "passed {} in {:.2} s, {} MiB and {} processes at most",
                built.passed,
                built.took.as_secs_f64(),
                built.peak_memory / 1024 / 1024,
                built.most_processes
            );
            if let Some(module) = &built.module {
                println!(
                    "module {} {} bytes {}",
                    module.path.display(),
                    module.bytes,
                    module.sha256
                );
            }
            for message in &built.messages {
                println!("{message:?}");
            }
        }
        Err(error) => {
            println!("{error:?}");
            std::process::exit(1);
        }
    }
}
