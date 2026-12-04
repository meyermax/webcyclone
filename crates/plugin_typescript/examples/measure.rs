//! The numbers of `docs/plans/stage-4/report-step-2-typescript.md`, measured in the process:
//!
//! `cargo run --release -p webcyclone-plugin-typescript --example measure -- <empty folder for the cache>`
//!
//! The compilation of the module without a cache and from it; one file of 100, 1000 and 10 000 lines and the
//! plugin of five files of the probe, end to end as a caller sees it (a thread, an instance per file); the
//! memory of the process before and after a thousand conversions; how deep a source may nest.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use futures_lite::future::block_on;
use webcyclone_plugin_typescript::{Code, Converter, Limits};

fn rss_kib() -> u64 {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("a number from ps")
}

fn ms(duration: Duration) -> String {
    format!("{:.3} ms", duration.as_secs_f64() * 1e3)
}

/// Median and worst of `runs` after three runs to warm up.
fn time(runs: usize, mut work: impl FnMut()) -> (Duration, Duration) {
    for _ in 0..3 {
        work();
    }
    let mut samples: Vec<Duration> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .collect();
    samples.sort();
    (samples[runs / 2], samples[runs - 1])
}

/// TypeScript of `lines` lines: interfaces, functions with types, generic classes with modifiers.
fn source(lines: usize) -> String {
    let mut text = String::new();
    for n in 0..lines / 10 {
        text.push_str(&format!(
            "interface Item{n} {{ id: string; count: number; tags?: readonly string[] }}\n\
             export function total{n}(items: readonly Item{n}[], scale: number = 1): number {{\n  \
             let sum: number = 0;\n  \
             for (const item of items) sum += item.count * scale;\n  \
             return sum as number;\n\
             }}\n\
             export class Store{n}<T extends Item{n}> {{\n  \
             private readonly items: T[] = [];\n  \
             add(item: T): void {{ this.items.push(item); }}\n\
             }}\n"
        ));
    }
    text
}

/// `measure <cache> memory`: a process that only starts from the cache and converts, as the application will.
fn memory(cache: PathBuf) {
    println!("start: RSS {} KiB", rss_kib());
    let converter = block_on(Converter::start(Some(cache))).expect("started");
    println!("started from the cache: RSS {} KiB", rss_kib());
    for lines in [1000, 10_000] {
        let text = source(lines);
        block_on(converter.convert_file("src/main.ts".to_owned(), text.clone(), Limits::default()))
            .expect("converted");
        let mut after = vec![rss_kib()];
        for _ in 0..3 {
            for _ in 0..1000 {
                block_on(converter.convert_file(
                    "src/main.ts".to_owned(),
                    text.clone(),
                    Limits::default(),
                ))
                .expect("converted");
            }
            after.push(rss_kib());
        }
        let after: Vec<_> = after.iter().map(|kib| format!("{kib} KiB")).collect();
        println!(
            "{lines} lines: RSS after the first conversion, then after each 1000 more: {}",
            after.join(", ")
        );
    }
}

fn main() {
    let cache = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("measure <empty folder for the cache> [memory]"),
    );
    if std::env::args().nth(2).as_deref() == Some("memory") {
        return memory(cache);
    }
    println!("start: RSS {} KiB", rss_kib());

    let mut compile = Vec::new();
    for _ in 0..3 {
        let start = Instant::now();
        block_on(Converter::start(None)).expect("started");
        compile.push(start.elapsed());
    }
    compile.sort();
    println!(
        "compilation without a cache: {} (of 3: {})",
        ms(compile[1]),
        compile
            .iter()
            .map(|d| ms(*d))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let start = Instant::now();
    block_on(Converter::start(Some(cache.clone()))).expect("started");
    println!("compilation into an empty cache: {}", ms(start.elapsed()));
    let (median, worst) = time(5, || {
        block_on(Converter::start(Some(cache.clone()))).expect("started");
    });
    println!(
        "start from the cache: median {}, worst {} (5 runs)",
        ms(median),
        ms(worst)
    );
    let converter = block_on(Converter::start(Some(cache.clone()))).expect("started");
    println!("converter ready: RSS {} KiB", rss_kib());

    for lines in [100, 1000, 10_000] {
        let text = source(lines);
        let (median, worst) = time(51, || {
            block_on(converter.convert_file(
                "src/main.ts".to_owned(),
                text.clone(),
                Limits::default(),
            ))
            .expect("converted");
        });
        println!(
            "{lines} lines ({} bytes), one file: median {}, worst {} (51 runs)",
            text.len(),
            ms(median),
            ms(worst)
        );
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/plugin-multi");
    let files: BTreeMap<String, String> = [
        "src/main.ts",
        "src/util.ts",
        "src/model/index.ts",
        "src/model/item.ts",
        "src/npm.ts",
    ]
    .iter()
    .map(|path| {
        (
            (*path).to_owned(),
            std::fs::read_to_string(root.join(path)).expect("a sample"),
        )
    })
    .collect();
    let (median, worst) = time(51, || {
        block_on(converter.convert(files.clone(), "src/main.ts".to_owned(), Limits::default()))
            .expect("converted");
    });
    println!(
        "the plugin of five files (4 in its graph): median {}, worst {} (51 runs)",
        ms(median),
        ms(worst)
    );
    let (median, worst) = time(51, || {
        block_on(converter.convert_folder(
            root.clone(),
            "src/main.ts".to_owned(),
            Limits::default(),
        ))
        .expect("converted");
    });
    println!(
        "the same from its folder on the disk: median {}, worst {} (51 runs)",
        ms(median),
        ms(worst)
    );

    for lines in [1000, 10_000] {
        let text = source(lines);
        let before = rss_kib();
        let start = Instant::now();
        for _ in 0..1000 {
            block_on(converter.convert_file(
                "src/main.ts".to_owned(),
                text.clone(),
                Limits::default(),
            ))
            .expect("converted");
        }
        println!(
            "1000 conversions of {lines} lines: {} s; RSS before {before} KiB, after {} KiB",
            start.elapsed().as_secs_f64(),
            rss_kib()
        );
    }

    for (what, make) in [
        (
            "brackets",
            (|depth: usize| {
                format!(
                    "export const x = {}{};\n",
                    "[".repeat(depth),
                    "]".repeat(depth)
                )
            }) as fn(usize) -> String,
        ),
        ("conditionals", |depth| {
            format!(
                "export const x = {}b{};\n",
                "a ? ".repeat(depth),
                " : c".repeat(depth)
            )
        }),
        ("calls", |depth| {
            format!(
                "export const x = {}0{};\n",
                "f(".repeat(depth),
                ")".repeat(depth)
            )
        }),
        ("arrows", |depth| {
            format!("export const x = {}0;\n", "() => ".repeat(depth))
        }),
    ] {
        let converts = |depth: usize| {
            block_on(converter.convert_file(
                "src/deep.ts".to_owned(),
                make(depth),
                Limits::default(),
            ))
            .map(|_| ())
        };
        let (mut low, mut high) = (1, 100_000);
        while high - low > 1 {
            let middle = (low + high) / 2;
            match converts(middle) {
                Ok(()) => low = middle,
                Err(problems) => {
                    assert_eq!(
                        problems[0].code,
                        Code::TooDeep,
                        "{what} {middle}: {problems:?}"
                    );
                    high = middle;
                }
            }
        }
        let start = Instant::now();
        let problems = converts(100_000).expect_err("too deep");
        println!(
            "{what}: the deepest that converts {low}; 100 000 deep: {} in {}",
            problems[0].code,
            ms(start.elapsed())
        );
    }
    println!("end: RSS {} KiB", rss_kib());
}
