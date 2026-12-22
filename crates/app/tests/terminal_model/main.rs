//! RU-7 (stage R, docs/decisions/0160): the model of the terminal of the branch draws the same screen as the one of
//! `main` for the same bytes. Each fixture below is fed to a session of the size 40×10; what the screen then shows —
//! the characters, the colors and the attributes of the cells, the cursor, the modes, the history, what the model told
//! — is compared with `crates/app/tests/golden/r5-model-<name>.txt`. The test is here and not in the plugin: it reads
//! and writes its goldens on the disk, which a built-in plugin does only through the core (AR-3).
//!
//! The goldens are made by `main`: the same file is built against the sources of the model of `main` (the crate
//! `webcyclone-builtin-terminal` without its view, `git show main:crates/builtin/terminal/src/…`) and run with
//! `WEBCYCLONE_BLESS=1` (docs/plans/stage-r/report-terminal.md, «Сравнение с main»). Run here without it, the test
//! compares; with it, it writes the goldens of this branch, and the diff shows what changed.

use std::{fmt::Write as _, path::Path, sync::Arc};

use webcyclone_builtin_terminal::session::{GridSize, Session, Told};
use webcyclone_plugin_api::{
    BoxFuture,
    errors::ApiError,
    processes::{ForegroundGroup, ProcessCommand, ProcessOutput, Processes, TerminalSize},
    texts::Message,
};

/// The bytes of the fixtures: what programs write.
fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let mut long = String::new();
    for line in 1..=10_000 {
        let _ = write!(long, "line {line} \x1b[3{}mcolored\x1b[0m\r\n", line % 8);
    }
    vec![
        (
            "colors",
            b"\x1b[31mred\x1b[0m \x1b[1;32mbold green\x1b[0m \x1b[44mon blue\x1b[0m\r\n\
              \x1b[91mbright\x1b[0m \x1b[38;5;196m196\x1b[0m \x1b[48;5;240mgray\x1b[0m \
              \x1b[38;2;1;2;3mspec\x1b[0m\r\n\
              \x1b[1mb\x1b[3mi\x1b[4mu\x1b[9ms\x1b[7mr\x1b[2md\x1b[8mh\x1b[0m.\r\n\
              \x1b[4:3mcurly\x1b[0m \x1b[21mdouble\x1b[0m\r\n"
                .to_vec(),
        ),
        (
            "cursor",
            b"one\r\ntwo\r\nthree\x1b[2;2HX\x1b[K\r\n\x1b[5;10Hfar\x1b[1Gstart\tTab\x08!\x1b[3;1H\x1b[J"
                .to_vec(),
        ),
        (
            "wide",
            "日本語 e\u{301} 🦀 ok\r\nab日\r\n".as_bytes().to_vec(),
        ),
        (
            "wrap",
            format!("{}\r\nshort\r\n", "0123456789".repeat(5)).into_bytes(),
        ),
        (
            "scroll",
            {
                let mut bytes: Vec<u8> = (1..=25)
                    .flat_map(|line| format!("row {line}\r\n").into_bytes())
                    .collect();
                bytes.extend_from_slice(b"\x1b[2;4r\x1b[4;1H\nin\nregion\x1b[r\x1bM");
                bytes
            },
        ),
        (
            "second-screen",
            b"main\r\n\x1b[?1049h\x1b[Hvim\x1b[5;5H~\x1b[?1049l after\r\n".to_vec(),
        ),
        (
            "title-and-links",
            b"\x1b]0;my title\x07\x1b]8;;https://example.org/a\x1b\\link\x1b]8;;\x1b\\ \
              src/main.ts:2:5\r\n\x1b]2;second\x07"
                .to_vec(),
        ),
        (
            "modes",
            b"\x1b[?2004h\x1b[?1h\x1b[?1000h\x1b[?1006h\x1b[?25l\x1b[5 qmodes\r\n".to_vec(),
        ),
        ("ten-thousand-lines", long.into_bytes()),
    ]
}

/// A program that is never started: the fixtures are fed to the model.
struct NoProcesses;

impl Processes for NoProcesses {
    fn start(&self, _: String, _: ProcessCommand) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async { Err(refused()) })
    }

    fn write(&self, _: u32, _: Vec<u8>) -> Result<(), ApiError> {
        Ok(())
    }

    fn close_input(&self, _: u32) -> Result<(), ApiError> {
        Ok(())
    }

    fn read(&self, _: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        Box::pin(async { Err(refused()) })
    }

    fn kill(&self, _: u32) -> Result<(), ApiError> {
        Ok(())
    }

    fn finish_before_leaving(&self, _: u32, _: Message) -> Result<(), ApiError> {
        Ok(())
    }

    fn resize(&self, _: u32, _: TerminalSize) -> Result<(), ApiError> {
        Ok(())
    }

    fn foreground(&self, _: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        Ok(None)
    }
}

fn refused() -> ApiError {
    ApiError {
        code: "test.no-process".into(),
        place: "test".into(),
        message: "no process".into(),
        expected: "none".into(),
        fix: "none".into(),
        source: None,
    }
}

/// What the screen shows, as a text: the lines, then each run of cells with the same colors and attributes.
fn dump(session: &Session) -> String {
    let snapshot = session.snapshot().expect("the model is free");
    let mut out = String::new();
    let _ = writeln!(out, "screen:\n{}", snapshot.text());
    let _ = writeln!(
        out,
        "cursor: {:?} {:?}\nmode: {:?}\noffset: {} history: {}",
        snapshot.cursor,
        snapshot.cursor_shape,
        snapshot.mode,
        snapshot.display_offset,
        snapshot.history
    );
    for (line, cells) in snapshot.rows.iter().enumerate() {
        let mut runs: Vec<(usize, usize, String, String)> = Vec::new();
        for (column, cell) in cells.iter().enumerate() {
            let look = format!(
                "fg {:?} bg {:?} flags {:?}{}",
                cell.fg,
                cell.bg,
                cell.flags,
                if cell.selected { " selected" } else { "" }
            );
            let mut text = cell.c.to_string();
            if let Some(marks) = &cell.zerowidth {
                text.extend(marks);
            }
            match runs.last_mut() {
                Some(run) if run.3 == look => {
                    run.1 = column + 1;
                    run.2.push_str(&text);
                }
                _ => runs.push((column, column + 1, text, look)),
            }
        }
        for (start, end, text, look) in runs {
            if text.trim().is_empty()
                && look.contains("Named(Foreground) bg Named(Background) flags Flags(0x0)")
            {
                continue;
            }
            let _ = writeln!(out, "{line}:{start}..{end} {text:?} {look}");
        }
    }
    for told in session.take_told() {
        if !matches!(told, Told::Ended(_)) {
            let _ = writeln!(out, "told: {told:?}");
        }
    }
    out
}

/// RU-7: for every fixture, the screen of the model is the one `main` drew for the same bytes.
#[test]
fn ru7_the_model_draws_the_screen_of_main_for_the_same_bytes() {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let bless = std::env::var_os("WEBCYCLONE_BLESS").is_some_and(|value| value != "0");
    let mut differ = Vec::new();
    for (name, bytes) in fixtures() {
        let session = Session::new(
            Arc::new(NoProcesses),
            GridSize {
                columns: 40,
                lines: 10,
            },
        );
        session.feed(&bytes);
        let actual = dump(&session);
        let path = goldens.join(format!("r5-model-{name}.txt"));
        if bless {
            std::fs::create_dir_all(&goldens).expect("the directory of the goldens");
            std::fs::write(&path, &actual).expect("the golden is written");
            continue;
        }
        let want = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("no golden {}", path.display()));
        if want != actual {
            let fresh = std::env::temp_dir().join(format!("webcyclone-r5-model-{name}.txt"));
            let _ = std::fs::write(&fresh, &actual);
            differ.push(format!(
                "{name}: {} differs from {}",
                fresh.display(),
                path.display()
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "the screen differs from main's:\n  {}",
        differ.join("\n  ")
    );
}
