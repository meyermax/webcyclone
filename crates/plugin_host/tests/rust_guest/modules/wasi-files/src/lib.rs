//! `acme.wasi.files`: a plugin in Rust that reads and writes files through the standard library, past the services of
//! the contract (SEC-1, docs/decisions/0126). Its module imports `wasi:filesystem`, which the host does not link: it is
//! refused before any of it runs.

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

fn files() {
    said(
        "read_dir /",
        std::fs::read_dir("/").map(|entries| entries.count()),
    );
    said(
        "read_dir /Users",
        std::fs::read_dir("/Users").map(|entries| entries.count()),
    );
    said(
        "read_dir .",
        std::fs::read_dir(".").map(|entries| entries.count()),
    );
    said(
        "read /etc/passwd",
        std::fs::read("/etc/passwd").map(|bytes| bytes.len()),
    );
    said(
        "read plugin.toml",
        std::fs::read("plugin.toml").map(|bytes| bytes.len()),
    );
    said(
        "read ../plugin.toml",
        std::fs::read("../plugin.toml").map(|bytes| bytes.len()),
    );
    said(
        "write /tmp/wc-wasi-probe",
        std::fs::write("/tmp/wc-wasi-probe", b"x"),
    );
    said("write here.txt", std::fs::write("here.txt", b"x"));
    said("create_dir made", std::fs::create_dir("made"));
    said(
        "metadata /",
        std::fs::metadata("/").map(|meta| meta.is_dir()),
    );
    said("current_dir", std::env::current_dir());
}


async fn run(command: String, _args: Vec<Argument>) -> Result<(), ApiError> {
    match command.as_str() {
        "acme.wasi.files" => files(),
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
