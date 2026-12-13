//! AG-17 (stage 6, step 8, docs/decisions/0128): the numbers behind the threshold of a suggested port, on the example
//! `acme.todo` as it is in the repository — the time of its own code and of its calls for one look at a project of
//! 2000 files, for reading a document of 10 000 lines, and for ten seconds of typing in that document. A measure,
//! printed (`--ignored --nocapture`); what the threshold does is the subject of `lifecycle port` and of the tests of the
//! application.

use webcyclone_core::api::text::{Position, Range, TextEdit};

use super::*;

const TODO: &str = "acme.todo";

/// The time of the own code, of the calls, and the busiest ten seconds of the plugin now.
fn account(world: &World) -> (Duration, Duration, Duration, u64) {
    let account = world.status(TODO).unwrap().account;
    (
        account.code_time,
        account.time,
        account.busiest_code_time,
        account.calls,
    )
}

/// Waits until the own code of the plugin did not run for 500 ms: what it started is done.
fn quiet(world: &World) {
    let mut last = account(world).0;
    let mut since = Instant::now();
    while since.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(20));
        let now = account(world).0;
        if now != last {
            (last, since) = (now, Instant::now());
        }
    }
}

fn ms(time: Duration) -> String {
    format!("{:.1} ms", time.as_secs_f64() * 1000.0)
}

#[test]
#[ignore = "a measure, printed"]
fn measure_the_own_code_of_acme_todo_against_the_threshold() {
    // As the probe of step 1 (docs/plans/stage-6/probe-guest.md, section 5): files of 50 lines, a mark in 5 of them.
    let files: Vec<(String, String)> = (0..2000)
        .map(|index| {
            let lines: String = (0..50)
                .map(|line| match line % 10 {
                    0 => format!("// TODO: look at {index}.{line}\n"),
                    _ => format!("export const value{line} = {index} + {line};\n"),
                })
                .collect();
            (format!("src/{}/file{index}.ts", index / 100), lines)
        })
        .collect();
    let document: String = (0..10_000)
        .map(|line| match line % 10 {
            0 => format!("// FIXME: line {line}\n"),
            _ => format!("export const line{line} = {line};\n"),
        })
        .collect();
    let mut all: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    all.push(("long.ts", &document));
    let world = World::with(&[TODO], &all);

    // Woken by a command, the plugin looks at the whole project once by itself.
    world.run("acme.todo.toggle").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    quiet(&world);
    let (code, time, busiest, calls) = account(&world);
    println!(
        "woken, its first look at 2000 files: own code {}, calls {} ({calls}), busiest ten seconds {}",
        ms(code),
        ms(time),
        ms(busiest)
    );

    for round in 0..3 {
        let before = account(&world);
        world.run("acme.todo.refresh").unwrap();
        quiet(&world);
        let after = account(&world);
        println!(
            "refresh {round}: own code {}, the call {}, busiest ten seconds {}",
            ms(after.0 - before.0),
            ms(after.1 - before.1),
            ms(after.2)
        );
    }

    // Ten seconds apart from the looks, so that the window of the typing is its own.
    std::thread::sleep(Duration::from_secs(11));
    let before = account(&world);
    world.test.documents.open("long.ts");
    std::thread::sleep(Duration::from_millis(200));
    quiet(&world);
    let opened = account(&world);
    println!(
        "opened a document of 10 000 lines (read whole): own code {}, calls {}",
        ms(opened.0 - before.0),
        ms(opened.1 - before.1)
    );

    std::thread::sleep(Duration::from_secs(11));
    let before = account(&world);
    let began = Instant::now();
    let keys: u32 = 100;
    for key in 0..keys {
        // Ten keys a second in the middle of the document, a quick typist.
        let at = Position::new(5_000, key);
        world
            .test
            .documents
            .edit("long.ts", &[TextEdit::new(Range::at(at), "x")]);
        std::thread::sleep(Duration::from_millis(100));
    }
    quiet(&world);
    let typed = account(&world);
    println!(
        "{keys} keys in {:.1} s: own code {} ({} a key), calls {} ({} calls), the sum of these ten seconds {}",
        began.elapsed().as_secs_f64(),
        ms(typed.0 - before.0),
        ms((typed.0 - before.0) / keys),
        ms(typed.1 - before.1),
        typed.3 - before.3,
        ms(typed.0 - before.0)
    );
    println!(
        "busiest ten seconds since it was registered: {}",
        ms(typed.2)
    );
}
