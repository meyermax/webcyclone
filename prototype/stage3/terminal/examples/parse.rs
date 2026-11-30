//! The model alone, without a window and a pseudo-terminal: how fast alacritty_terminal parses the output
//! of `yes`, `seq 1 10000000` and a file of 100 MB, and how much memory its scrollback takes.
//!
//!   cargo run --release --example parse -- <columns> <lines> <scrollback>

use std::time::Instant;

use alacritty_terminal::{
    event::VoidListener,
    term::{Config, Term},
    vte::ansi::{Processor, StdSyncHandler},
};
use webcyclone_stage3_terminal_probe::{pty, session::Size};

fn main() {
    let mut arguments = std::env::args()
        .skip(1)
        .map(|a| a.parse::<usize>().expect("a number"));
    let columns = arguments.next().unwrap_or(200);
    let lines = arguments.next().unwrap_or(50);
    let scrollback = arguments.next().unwrap_or(10_000);

    // What a terminal gets from `yes`: the kernel turns `\n` into `\r\n` (ONLCR).
    let yes: Vec<u8> = b"y\r\n".repeat(35 * 1024 * 1024);
    let mut seq = Vec::with_capacity(80 * 1024 * 1024);
    for number in 1..=10_000_000u32 {
        seq.extend_from_slice(number.to_string().as_bytes());
        seq.extend_from_slice(b"\r\n");
    }
    // 100 MB of source-like lines of 100 characters, every tenth one with colors.
    let mut file = Vec::with_capacity(100 * 1024 * 1024);
    let mut n = 0u64;
    while file.len() < 100 * 1024 * 1024 {
        n += 1;
        if n % 10 == 0 {
            file.extend_from_slice(format!("\x1b[1;32m{n:>8}\x1b[0m \x1b[38;5;{}mconst value = compute(input, {n});\x1b[0m // Кириллица и ещё текст до конца строки xx\r\n", n % 256).as_bytes());
        } else {
            file.extend_from_slice(format!("{n:>8} export function name{n}(argument: string): number {{ return argument.length + {n}; }}  \r\n").as_bytes());
        }
    }
    println!("grid {columns}x{lines}, scrollback {scrollback} lines");
    for (name, bytes) in [
        ("yes, y\\r\\n (105 MB)", &yes),
        ("seq 1 10000000", &seq),
        ("file 100 MB", &file),
    ] {
        let before = pty::resident_bytes(std::process::id()).unwrap_or(0);
        let config = Config {
            scrolling_history: scrollback,
            ..Config::default()
        };
        let mut term = Term::new(config, &Size { columns, lines }, VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        let started = Instant::now();
        // In parts of 64 KiB, as they come from a pseudo-terminal.
        for part in bytes.chunks(64 * 1024) {
            parser.advance(&mut term, part);
        }
        let elapsed = started.elapsed();
        let after = pty::resident_bytes(std::process::id()).unwrap_or(0);
        let megabytes = bytes.len() as f64 / 1_048_576.;
        println!(
            "{name}: {:.1} MiB in {:.0} ms = {:.0} MiB/s; resident memory +{:.1} MiB",
            megabytes,
            elapsed.as_secs_f64() * 1000.,
            megabytes / elapsed.as_secs_f64(),
            (after as f64 - before as f64) / 1_048_576.
        );
        drop(term);
    }
}
