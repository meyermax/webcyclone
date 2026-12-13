//! A plugin in Rust that fails on purpose (`acme.faults`, docs/decisions/0126): what becomes of a call and of the
//! instance when a Rust guest panics, computes without end, takes memory without end, recurses without end, waits past
//! its limit, answers more than the host takes, or writes to its stderr.

use std::{cell::Cell, hint::black_box, io::Write as _};

use webcyclone_plugin_sdk::{
    Handlers, Plugin,
    api::{background, commands::Argument, errors::ApiError},
};

thread_local! {
    /// How many commands this instance ran: its memory, which a trap loses.
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

#[inline(never)]
fn deeper(depth: u64, frame: [u64; 64]) -> u64 {
    let frame = black_box(frame);
    if depth == u64::MAX {
        return frame[0];
    }
    deeper(depth + 1, frame).wrapping_add(frame[(depth % 64) as usize])
}

async fn run(command: String, _args: Vec<Argument>) -> Result<(), ApiError> {
    let count = COUNT.get() + 1;
    COUNT.set(count);
    match command.as_str() {
        "acme.faults.count" => {
            webcyclone_plugin_sdk::log(&format!("count {count}"));
            Ok(())
        }
        "acme.faults.panic" => panic!("acme.faults: a panic on purpose at the call {count}"),
        "acme.faults.loop" => {
            let mut spins = 0u64;
            loop {
                spins = black_box(spins.wrapping_add(1));
            }
        }
        "acme.faults.grow" => {
            let mut kept: Vec<Vec<u8>> = Vec::new();
            loop {
                let mut chunk = vec![0u8; 1 << 20];
                chunk[0] = black_box(1);
                kept.push(chunk);
                black_box(&kept);
            }
        }
        "acme.faults.recurse" => {
            let deep = deeper(0, [count; 64]);
            Err(webcyclone_plugin_sdk::error(
                "acme.faults.deep",
                format!("{deep}"),
                "",
            ))
        }
        // Waits again and again: the limit stops it at an `.await`, softly.
        "acme.faults.wait" => loop {
            background::sleep(5).await;
        },
        // What a plugin that writes to its stderr all its life does: nothing ends.
        "acme.faults.chatter" => {
            for line in 0..20_000 {
                eprintln!("acme.faults: line {line} of what the plugin says to nobody");
            }
            Ok(())
        }
        // A megabyte of stderr, then a panic: its line is what the error says, and nothing of the megabyte.
        "acme.faults.flood" => {
            let _ = std::io::stderr().write_all(&vec![b'e'; 1 << 20]);
            panic!("acme.faults: a panic after a megabyte of stderr")
        }
        _ => Err(webcyclone_plugin_sdk::error(
            "acme.faults.unknown",
            command,
            "",
        )),
    }
}

/// A text of the size the window asks for: `acme.faults.limit` — the limit of an answer the host gave —,
/// `acme.faults.over` — one byte more.
async fn text(window: String) -> Result<String, ApiError> {
    let limit = webcyclone_plugin_sdk::limits().map_or(0, |limits| limits.response_bytes as usize);
    match window.as_str() {
        "acme.faults.limit" => Ok("x".repeat(limit)),
        "acme.faults.over" => Ok("x".repeat(limit + 1)),
        _ => Ok(String::new()),
    }
}

struct Faults;

impl Plugin for Faults {
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new().command_run(run).tool_window_text(text))
    }
}

webcyclone_plugin_sdk::export!(Faults);
