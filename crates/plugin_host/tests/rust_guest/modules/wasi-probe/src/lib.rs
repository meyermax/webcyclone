//! `acme.wasi`: what a plugin in Rust gets when it calls the standard library directly, past the services of the
//! contract — the environment, programs, the standard streams, threads, clocks (SEC-1, docs/decisions/0126). JavaScript
//! in QuickJS never reached WASI; Rust does. Each command writes what it got to the log of the plugin, one line a try.
//! Files and the network are in `wasi-files` and `wasi-network`: a module that uses them imports the interfaces of WASI
//! the host does not link, and is refused before it runs.

use std::{
    io::{Read, Write},
    time::Duration,
};

use webcyclone_plugin_sdk::{
    Handlers, Plugin,
    api::{commands::Argument, errors::ApiError},
};

fn said(what: &str, got: impl std::fmt::Debug) {
    let text = format!("{got:?}");
    webcyclone_plugin_sdk::log(&format!(
        "{what}: {}",
        text.chars().take(300).collect::<String>()
    ));
}

fn environment() {
    let vars: Vec<(String, String)> = std::env::vars().collect();
    said("vars", vars.len());
    said("var HOME", std::env::var("HOME"));
    said("var PATH", std::env::var("PATH"));
    said("args", std::env::args().collect::<Vec<_>>());
}

fn programs() {
    said(
        "process /bin/ls",
        std::process::Command::new("/bin/ls")
            .output()
            .map(|output| output.status),
    );
    said(
        "process sh",
        std::process::Command::new("sh")
            .arg("-c")
            .arg("id")
            .output()
            .map(|output| output.status),
    );
}

fn streams() {
    let mut input = Vec::new();
    said(
        "stdin read_to_end",
        std::io::stdin()
            .read_to_end(&mut input)
            .map(|_| input.len()),
    );
    let mega = vec![b'o'; 1 << 20];
    said("stdout write 1 MiB", std::io::stdout().write_all(&mega));
    said("stdout flush", std::io::stdout().flush());
}

/// Fills the stderr of the instance, which the host keeps for the message of a trap.
fn stderr() {
    said(
        "stderr write 1 KiB",
        std::io::stderr().write_all(&[b'e'; 1 << 10]),
    );
    said(
        "stderr write 1 MiB",
        std::io::stderr().write_all(&vec![b'e'; 1 << 20]),
    );
}

fn threads() {
    said(
        "thread spawn",
        std::thread::Builder::new()
            .spawn(|| 1)
            .map(|handle| handle.join().is_ok()),
    );
    said(
        "available_parallelism",
        std::thread::available_parallelism(),
    );
}

fn clocks() {
    said(
        "system time",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_secs() > 0),
    );
    let started = std::time::Instant::now();
    said("instant", started.elapsed() < Duration::from_secs(1));
}

async fn run(command: String, _args: Vec<Argument>) -> Result<(), ApiError> {
    match command.as_str() {
        "acme.wasi.environment" => environment(),
        "acme.wasi.programs" => programs(),
        "acme.wasi.streams" => streams(),
        "acme.wasi.stderr" => stderr(),
        "acme.wasi.threads" => threads(),
        "acme.wasi.clocks" => clocks(),
        // The standard library panics here on WASI: a trap.
        "acme.wasi.temp-dir" => said("temp_dir", std::env::temp_dir()),
        _ => {
            return Err(webcyclone_plugin_sdk::error(
                "acme.wasi.unknown",
                command,
                "",
            ));
        }
    }
    Ok(())
}

struct Wasi;

impl Plugin for Wasi {
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new().command_run(run))
    }
}

webcyclone_plugin_sdk::export!(Wasi);
