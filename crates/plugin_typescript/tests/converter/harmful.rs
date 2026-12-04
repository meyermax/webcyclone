//! PL-16, REL-1: a hostile source is an error with a code in a bounded time; the process lives, and the next
//! conversion works. In a process the first two inputs abort it
//! (`pl16_in_process_a_deep_source_aborts_the_process` of the guest, ignored: run it by hand).

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use futures_lite::future::{block_on, poll_once};
use webcyclone_plugin_typescript::{Code, Limits};

use crate::{codes, convert, convert_one, convert_with, converter, places};

/// What a harmful input may cost at most, on a busy machine and a debug build of the host.
const BOUND: Duration = Duration::from_secs(20);

const NORMAL: &str = "export function add(a: number, b: number): number {\n  return a + b;\n}\n";

fn brackets(depth: usize) -> String {
    format!(
        "export const x = {}{};\n",
        "[".repeat(depth),
        "]".repeat(depth)
    )
}

fn conditionals(depth: usize) -> String {
    format!(
        "export const x = {}b{};\n",
        "a ? ".repeat(depth),
        " : c".repeat(depth)
    )
}

fn calls(depth: usize) -> String {
    format!(
        "export const x = {}0{};\n",
        "f(".repeat(depth),
        ")".repeat(depth)
    )
}

/// The input gives the error `code` within [`BOUND`], and a normal file converts after it.
fn assert_refused(
    what: &str,
    code: Code,
    run: impl FnOnce() -> Vec<webcyclone_plugin_typescript::Problem>,
) {
    let start = Instant::now();
    let problems = run();
    let took = start.elapsed();
    assert!(
        codes(&problems).contains(&code),
        "{what}: expected {code}, got {problems:#?}"
    );
    assert!(took < BOUND, "{what}: took {took:?}");
    let next = convert_one("src/next.ts", NORMAL);
    assert!(next.is_ok(), "{what}: the next conversion failed: {next:?}");
    eprintln!("{what}: {code} in {took:?}");
}

#[test]
fn pl16_harmful_sources_are_errors_and_the_next_conversion_works() {
    assert_refused("[[[… of depth 100 000", Code::TooDeep, || {
        convert_one("src/deep.ts", &brackets(100_000)).expect_err("refused")
    });
    assert_refused("100 000 nested ?:", Code::TooDeep, || {
        convert_one("src/deep.ts", &conditionals(100_000)).expect_err("refused")
    });
    assert_refused("100 000 nested calls", Code::TooDeep, || {
        convert_one("src/deep.ts", &calls(100_000)).expect_err("refused")
    });
    assert_refused("a file of 64 MiB", Code::TooBig, || {
        let big = format!("export const x = 1;\n{}", " ".repeat(64 << 20));
        convert_one("src/big.ts", &big).expect_err("refused")
    });
    assert_refused("100 000 files", Code::TooBig, || {
        let files: BTreeMap<String, String> = (0..100_000)
            .map(|index| (format!("src/f{index}.ts"), String::new()))
            .collect();
        block_on(converter().convert(files, "src/f0.ts".to_owned(), Limits::default()))
            .expect_err("refused")
    });
    assert_refused("the character NUL", Code::NotText, || {
        let problems =
            convert_one("src/nul.ts", "const a = 1;\nconst b = \"ё\0\";\n").expect_err("refused");
        assert_eq!(places(&problems), ["src/nul.ts:2:13 [plugin.not-text]"]);
        problems
    });
    assert_refused("17 MiB in files of 2 MiB", Code::TooBig, || {
        let file = format!("export const x = 1;\n{}", " ".repeat(2 << 20));
        let files: Vec<(String, &str)> = (0..9)
            .map(|index| (format!("src/f{index}.ts"), file.as_str()))
            .collect();
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), *text))
            .collect();
        convert(&borrowed, "src/f0.ts").expect_err("refused")
    });
}

#[test]
fn pl16_the_memory_and_the_time_of_a_conversion_are_limited() {
    let source = format!(
        "{NORMAL}{}",
        "export const items: number[] = [1, 2, 3];\n".repeat(20_000)
    );
    // The module starts with a little more than 8 MiB, its stack: 12 MiB leave less room for the heap than
    // 20 000 lines need, so the allocator of the guest is refused a growth.
    let small = Limits {
        memory_bytes: 12 << 20,
        ..Limits::default()
    };
    assert_refused("12 MiB of memory for 20 000 lines", Code::TooBig, || {
        convert_with(&[("src/big.ts", &source)], "src/big.ts", small).expect_err("refused")
    });
    // 80 000 lines take about 50 ms in the module: the epoch interrupts it while it runs.
    let longer = format!(
        "{NORMAL}{}",
        "export const items: number[] = [1, 2, 3];\n".repeat(80_000)
    );
    let short = Limits {
        time: Duration::from_millis(1),
        ..Limits::default()
    };
    assert_refused("1 ms for 80 000 lines", Code::TooSlow, || {
        convert_with(&[("src/big.ts", &longer)], "src/big.ts", short).expect_err("refused")
    });
    assert!(convert_one("src/big.ts", &longer).is_ok());
    // The same file with the default limits.
    assert!(convert_one("src/big.ts", &source).is_ok());
}

#[test]
fn pl16_the_stack_takes_a_nesting_deeper_than_people_write() {
    for (what, source) in [
        ("brackets", brackets(1000)),
        ("conditionals", conditionals(1000)),
        ("calls", calls(1000)),
    ] {
        let converted = convert_one("src/nested.ts", &source);
        assert!(converted.is_ok(), "{what} nested 1000 deep: {converted:?}");
    }
}

#[test]
fn ar4_the_conversion_runs_on_a_thread_of_its_own() {
    let converter = converter();
    let file = format!(
        "{NORMAL}{}",
        "export const items: number[] = [1, 2, 3];\n".repeat(40_000)
    );
    let files: BTreeMap<String, String> = (0..8)
        .map(|index| (format!("src/f{index}.ts"), file.clone()))
        .collect();
    let mut entry = String::new();
    for index in 1..8 {
        entry.push_str(&format!("import './f{index}.ts';\n"));
    }
    let mut files = files;
    files.insert("src/main.ts".to_owned(), entry);
    let start = Instant::now();
    let mut future =
        Box::pin(converter.convert(files, "src/main.ts".to_owned(), Limits::default()));
    let created = start.elapsed();
    // Nobody polls the future while the thread converts: the first poll finds it still working.
    assert!(
        block_on(poll_once(&mut future)).is_none(),
        "the conversion was done before it was polled"
    );
    let converted = block_on(future).expect("converted");
    let total = start.elapsed();
    assert_eq!(converted.order.len(), 8);
    assert!(
        created * 4 < total,
        "the call took {created:?} of {total:?}: it converted in the calling thread"
    );
}
