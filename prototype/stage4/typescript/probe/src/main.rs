//! Probe of stage 4, step 1, "TypeScript": from the source of a plugin to JavaScript for QuickJS.
//! Throwaway reference code; the numbers of the report come from the commands in `../README.md`.

mod blank;
mod check;
mod engine;
mod generate;
mod graph;
mod position;
mod problem;
#[cfg(feature = "swc")]
mod swc;
mod t1;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use graph::How;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    match args.first().map(String::as_str) {
        Some("generate") => {
            let lines: usize = rest[0].parse().expect("lines");
            print!("{}", generate::source(lines));
        }
        Some("bench") => bench(&rest),
        Some("once") => once(&rest),
        Some("features") => features(Path::new(rest[0])),
        Some("errors") => errors(Path::new(rest[0])),
        Some("plugin") => plugin(Path::new(rest[0]), rest[1], rest.get(2).copied()),
        Some("reload") => reload(&rest),
        Some("show") => show(&rest),
        Some("compare") => compare(&rest),
        Some("freeze") => freeze(Path::new(rest[0]), rest[1]),
        #[cfg(feature = "watch")]
        Some("watch") => watch(&rest),
        Some("nesting") => {
            let source = std::fs::read_to_string(rest[0]).expect("file");
            let start = Instant::now();
            let depth = max_nesting(&source);
            println!("depth {depth} in {} us", micros(start.elapsed()));
        }
        _ => {
            eprintln!(
                "usage: probe generate <lines> | bench <runs> <lines>... | once <variant> <file> | features <dir> | \
                 errors <dir> | plugin <root> <entry> [call] | reload <root> <entry> <file> <runs> | show <variant> <file>"
            );
            std::process::exit(2);
        }
    }
}

/// The variants that turn one file into JavaScript.
const VARIANTS: &[&str] = &["oxc", "oxc-no-map", "oxc-parse", "oxc-blank", "swc-strip", "swc-transform"];

fn convert(variant: &str, path: &str, source: &str) -> Result<(String, Option<String>), Vec<problem::Problem>> {
    match variant {
        "oxc" | "oxc-no-map" | "oxc-erasable" => t1::transform(
            path,
            source,
            t1::Options {
                source_map: variant != "oxc-no-map",
                erasable_only: variant == "oxc-erasable",
            },
        )
        .map(|js| (js.code, js.map)),
        "oxc-blank" => blank::strip(path, source).map(|code| (code, None)),
        "oxc-parse" => t1::imports(path, source).map(|imports| (format!("{} imports", imports.len()), None)),
        #[cfg(feature = "swc")]
        "swc-strip" => swc::transform(path, source, swc::Mode::StripOnly, false).map(|js| (js.code, None)),
        #[cfg(feature = "swc")]
        "swc-transform" => swc::transform(path, source, swc::Mode::Transform, true).map(|js| (js.code, js.map)),
        other => panic!("unknown variant {other}"),
    }
}

fn stats(mut samples: Vec<Duration>) -> (Duration, Duration, Duration) {
    samples.sort();
    (samples[0], samples[samples.len() / 2], *samples.last().unwrap())
}

fn micros(duration: Duration) -> String {
    format!("{:.0}", duration.as_secs_f64() * 1e6)
}

/// `bench <runs> <lines>...`: every variant on generated sources; warm-up, then `runs` timings.
fn bench(rest: &[&str]) {
    let runs: usize = rest[0].parse().expect("runs");
    println!("lines\tbytes\tvariant\tmin_us\tmedian_us\tmax_us\tout_bytes\tmap_bytes");
    for lines in &rest[1..] {
        let lines: usize = lines.parse().expect("lines");
        let source = generate::source(lines);
        for variant in VARIANTS {
            let (code, map) = convert(variant, "bench.ts", &source).unwrap_or_else(|problems| {
                panic!("{variant}: {}", problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))
            });
            for _ in 0..3 {
                let _ = convert(variant, "bench.ts", &source);
            }
            let samples = (0..runs)
                .map(|_| {
                    let start = Instant::now();
                    let out = convert(variant, "bench.ts", &source);
                    let elapsed = start.elapsed();
                    std::hint::black_box(out).ok();
                    elapsed
                })
                .collect();
            let (min, median, max) = stats(samples);
            println!(
                "{lines}\t{}\t{variant}\t{}\t{}\t{}\t{}\t{}",
                source.len(),
                micros(min),
                micros(median),
                micros(max),
                code.len(),
                map.map_or(0, |map| map.len())
            );
        }
    }
}

/// `once <variant> <file>`: the first conversion in a fresh process, what the first activation pays.
fn once(rest: &[&str]) {
    if !STACK_THREAD.load(std::sync::atomic::Ordering::SeqCst)
        && let Ok(stack_kb) = std::env::var("PROBE_STACK_KB")
    {
        // On a thread of this stack size: what a conversion off the main thread has.
        let rest: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
        let stack = stack_kb.parse::<usize>().expect("PROBE_STACK_KB") * 1024;
        STACK_THREAD.store(true, std::sync::atomic::Ordering::SeqCst);
        std::thread::Builder::new()
            .stack_size(stack)
            .spawn(move || once(&rest.iter().map(String::as_str).collect::<Vec<_>>()))
            .expect("thread")
            .join()
            .expect("join");
        return;
    }
    let source = std::fs::read_to_string(rest[1]).expect("file");
    let start = Instant::now();
    let out = convert(rest[0], "once.ts", &source);
    let elapsed = start.elapsed();
    assert!(out.is_ok());
    let start = Instant::now();
    let _ = convert(rest[0], "once.ts", &source);
    println!("{}\tfirst_us={}\tsecond_us={}", rest[0], micros(elapsed), micros(start.elapsed()));
}

fn show(rest: &[&str]) {
    let source = std::fs::read_to_string(rest[1]).expect("file");
    match convert(rest[0], rest[1], &source) {
        Ok((code, map)) => {
            println!("{code}");
            if let Some(map) = map {
                println!("//# map: {map}");
            }
        }
        Err(problems) => problems.iter().for_each(|problem| println!("{problem}")),
    }
}

/// `features <dir>`: each sample through each variant, then through QuickJS.
fn features(dir: &Path) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("dir")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ts") && !path.ends_with("02-helper.ts"))
        .collect();
    files.sort();
    let hows: &[(&str, How)] = &[
        ("oxc", How::Oxc),
        ("oxc-erasable", How::OxcErasable),
        ("oxc-blank", How::OxcBlank),
        #[cfg(feature = "swc")]
        ("swc-strip", How::SwcStripOnly),
        #[cfg(feature = "swc")]
        ("swc-transform", How::SwcTransform),
    ];
    println!("file\tvariant\ttransform\tquickjs");
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        for (label, how) in hows {
            let (transform, run) = match graph::build(dir, &name, *how) {
                Ok(built) => {
                    let run = match engine::run(&built.graph, &name, None) {
                        Ok(value) => format!("ok `{value}`"),
                        Err(thrown) => format!("{}: {} {}", thrown.name, thrown.message, first_place(&thrown)),
                    };
                    ("ok".to_owned(), run)
                }
                Err(problems) => (
                    format!("refused: {}", problems.iter().map(ToString::to_string).collect::<Vec<_>>().join(" | ")),
                    "—".to_owned(),
                ),
            };
            println!("{name}\t{label}\t{transform}\t{run}");
        }
    }
    println!();
    println!("feature\tquickjs-ng 0.18.0 (rquickjs 0.15.0)");
    for (feature, script) in ENGINE_FEATURES {
        let answer = match engine::eval(script) {
            Ok(value) => format!("yes `{value}`"),
            Err(thrown) => format!("no: {}: {}", thrown.name, thrown.message),
        };
        println!("{feature}\t{answer}");
    }
}

fn first_place(thrown: &engine::Thrown) -> String {
    thrown
        .frames
        .first()
        .map(|frame| format!("at {}:{}:{}", frame.file, frame.line, frame.column))
        .unwrap_or_default()
}

/// What QuickJS understands, by edition of ECMAScript: syntax and built-ins.
const ENGINE_FEATURES: &[(&str, &str)] = &[
    ("ES2020 ?? ?. bigint", "(null ?? 1) + (({a:{b:2}}).a?.b) + Number(10n)"),
    ("ES2021 ||= numeric_separators", "let a = 0; a ||= 1_000; a"),
    ("ES2022 class fields, #private, static block, at, hasOwn, top-level await (module)", "class A { #x = 1; static y; static { A.y = 2 } get x() { return this.#x } }; new A().x + A.y + [1,2,3].at(-1) + Object.hasOwn({q:1}, 'q')"),
    ("ES2022 error cause", "new Error('e', { cause: 1 }).cause"),
    ("ES2023 findLast toSorted with", "[3,1,2].findLast(x => x > 1) + [3,1,2].toSorted().join('') + [1,2].with(0, 9).join('')"),
    ("ES2024 Object.groupBy Promise.withResolvers isWellFormed", "Object.keys(Object.groupBy([1,2,3], x => x % 2)).join('') + typeof Promise.withResolvers + 'a'.isWellFormed()"),
    ("ES2024 RegExp v flag", "/[\\p{L}--[a-z]]/v.test('Ж')"),
    ("ES2024 ArrayBuffer resize, transfer", "const b = new ArrayBuffer(1, { maxByteLength: 4 }); b.resize(2); b.byteLength + b.transfer().byteLength"),
    ("ES2025 Set methods", "new Set([1,2]).union(new Set([3])).size"),
    ("ES2025 Iterator helpers", "[1,2,3].values().map(x => x * 2).filter(x => x > 2).toArray().join(',')"),
    ("ES2025 Promise.try RegExp.escape Float16Array", "typeof Promise.try + RegExp.escape('a.b') + new Float16Array(1).length"),
    ("ES2025 duplicate named groups, regexp modifiers", "/(?<y>a)|(?<y>b)/.exec('b').groups.y + /(?i:A)b/.test('ab')"),
    ("ES2026 using, DisposableStack", "{ let out = 0; { using r = { [Symbol.dispose]() { out = 7 } }; } out + typeof DisposableStack }"),
    ("ES2026 Array.fromAsync, Error.isError, Uint8Array base64", "typeof Array.fromAsync + Error.isError(new Error()) + new Uint8Array([104,105]).toBase64()"),
    ("ES2026 Math.sumPrecise, Iterator.concat, Map getOrInsert", "typeof Math.sumPrecise + typeof Iterator.concat + new Map().getOrInsert('k', 3)"),
    ("Decorators (proposal, TypeScript 5)", "function d(f) { return f } class C { @d m() { return 1 } } new C().m()"),
    ("Temporal", "typeof Temporal"),
    ("Intl", "typeof Intl"),
    ("console, setTimeout (host)", "typeof console + ' ' + typeof setTimeout"),
];

/// `errors <dir>`: where each variant says an error is, against the source.
fn errors(dir: &Path) {
    println!("== parse errors (parse.ts)");
    let source = std::fs::read_to_string(dir.join("parse.ts")).unwrap();
    for variant in ["oxc", "oxc-blank", "swc-strip", "swc-transform"] {
        if let Err(problems) = convert(variant, "parse.ts", &source) {
            for problem in problems {
                println!("{variant}\t{problem}");
                println!("\t\tapi-error: {:?}", problem.api_error("acme.sample"));
            }
        }
    }
    println!("\n== what cannot be erased (unsupported.ts)");
    let source = std::fs::read_to_string(dir.join("unsupported.ts")).unwrap();
    for variant in ["oxc-erasable", "oxc-blank", "swc-strip"] {
        match convert(variant, "unsupported.ts", &source) {
            Err(problems) => problems.iter().for_each(|problem| println!("{variant}\t{problem}")),
            Ok(_) => println!("{variant}\tno error"),
        }
    }
    for name in ["runtime.ts", "reference.ts"] {
        println!("\n== error at run time ({name})");
        let hows: &[(&str, How)] = &[
            ("oxc + map", How::Oxc),
            ("oxc blank, no map", How::OxcBlank),
            #[cfg(feature = "swc")]
            ("swc strip-only, no map", How::SwcStripOnly),
            #[cfg(feature = "swc")]
            ("swc transform + map", How::SwcTransform),
        ];
        for (label, how) in hows {
            let built = graph::build(dir, name, *how).unwrap_or_else(|problems| panic!("{problems:?}"));
            let thrown = engine::run(&built.graph, name, Some("run")).expect_err("it throws");
            println!("{label}: {}: {}", thrown.name, thrown.message);
            for frame in &thrown.frames {
                let js = &built.graph.modules[&frame.file];
                let ts = &built.sources[&frame.file];
                let in_js = position::of_engine(js, frame.line, frame.column).expect("place in the JavaScript");
                let in_ts = match built.maps.get(&frame.file) {
                    Some(map) => map_back(map, in_js),
                    None => Some(in_js),
                };
                let excerpt = in_ts
                    .map(|at| {
                        let offset = position::to_offset(ts, at);
                        let line_end = ts[offset..].find('\n').map_or(ts.len(), |end| offset + end);
                        ts[offset..line_end].chars().take(24).collect::<String>()
                    })
                    .unwrap_or_default();
                println!(
                    "\tengine {}:{}:{} → js {in_js} → ts {} `{excerpt}`",
                    frame.file,
                    frame.line,
                    frame.column,
                    in_ts.map_or("?".to_owned(), |at| at.to_string()),
                );
            }
        }
    }
}

/// A place in printed JavaScript back to the TypeScript by its source map (path (b)).
fn map_back(map: &str, at: position::Position) -> Option<position::Position> {
    let map = oxc_sourcemap::SourceMap::from_json_string(map).ok()?;
    let table = map.generate_lookup_table();
    let token = map.lookup_token(&table, at.line, at.character)?;
    Some(position::Position {
        line: token.get_src_line(),
        character: token.get_src_col(),
    })
}

/// `plugin <root> <entry> [call]`: a plugin of several files built each way and run.
fn plugin(root: &Path, entry: &str, call: Option<&str>) {
    let hows: &[(&str, How)] = &[
        ("oxc", How::Oxc),
        ("oxc-blank", How::OxcBlank),
        #[cfg(feature = "swc")]
        ("swc-strip", How::SwcStripOnly),
    ];
    for (label, how) in hows {
        let start = Instant::now();
        match graph::build(root, entry, *how) {
            Ok(built) => {
                let elapsed = start.elapsed();
                println!("{label}: {} modules in {} us", built.graph.modules.len(), micros(elapsed));
                for ((from, specifier), to) in &built.graph.resolved {
                    println!("\t{from}: {specifier} → {to}");
                }
                match engine::run(&built.graph, entry, call) {
                    Ok(value) => println!("\tran: `{value}`"),
                    Err(thrown) => println!("\tthrew {}: {} {}", thrown.name, thrown.message, first_place(&thrown)),
                }
            }
            Err(problems) => {
                println!("{label}: refused");
                for problem in problems {
                    println!("\t{problem}");
                    println!("\t\tapi-error: {:?}", problem.api_error("acme.sample"));
                }
            }
        }
    }
}

/// `reload <root> <entry> <file> <runs>`: from writing a file of the plugin to the JavaScript of the
/// whole plugin, as a reload would do it: the changed file is read and converted again, the imports of
/// the graph are checked again; the other files come from the last build.
fn reload(rest: &[&str]) {
    let root = Path::new(rest[0]);
    let entry = rest[1];
    let changed = rest[2];
    let runs: usize = rest[3].parse().expect("runs");
    let original = std::fs::read_to_string(root.join(changed)).expect("file");
    for (label, how) in [("oxc", How::Oxc), ("oxc-blank", How::OxcBlank), #[cfg(feature = "swc")] ("swc-strip", How::SwcStripOnly)] {
        let mut whole = Vec::new();
        let mut one = Vec::new();
        let mut write = Vec::new();
        let mut built = graph::build(root, entry, how).expect("first build");
        for run in 0..runs {
            let text = format!("{original}\nexport const reloaded{run} = {run};\n");
            let start = Instant::now();
            std::fs::write(root.join(changed), &text).expect("write");
            let written = start.elapsed();
            // The whole plugin again: every file read, parsed, resolved, converted.
            let again = graph::build(root, entry, how).expect("build");
            let all = start.elapsed();
            // Only the changed file: read, its imports resolved, converted.
            let start_one = Instant::now();
            let source = std::fs::read_to_string(root.join(changed)).expect("read");
            let imports = t1::imports(changed, &source).expect("imports");
            for import in imports.iter().filter(|import| !import.type_only) {
                let target = graph::resolve(root, changed, &import.specifier).expect("resolve");
                built.graph.resolved.insert((changed.to_owned(), import.specifier.clone()), target);
            }
            let (code, _) = graph::transform(changed, &source, how).expect("transform");
            built.graph.modules.insert(changed.to_owned(), code);
            one.push(start_one.elapsed() + written);
            whole.push(all);
            write.push(written);
            std::hint::black_box(&again);
        }
        std::fs::write(root.join(changed), &original).expect("restore");
        let (_, write_median, write_max) = stats(write);
        let (_, one_median, one_max) = stats(one);
        let (_, whole_median, whole_max) = stats(whole);
        println!(
            "{label}\twrite median {} max {} us\tchanged file median {} max {} us\twhole plugin median {} max {} us",
            micros(write_median),
            micros(write_max),
            micros(one_median),
            micros(one_max),
            micros(whole_median),
            micros(whole_max)
        );
    }
}

/// `compare <file>...`: the eraser on oxc against `swc_ts_fast_strip` strip-only. Both keep every line
/// and every UTF-16 column, so the texts are compared as they are and line by line.
fn compare(files: &[&str]) {
    let mut sources: Vec<(String, String)> = files
        .iter()
        .map(|file| (file.to_string(), std::fs::read_to_string(file).expect("file")))
        .collect();
    for lines in [100, 1000, 10000] {
        sources.push((format!("generated {lines} lines"), generate::source(lines)));
    }
    for (name, source) in sources {
        let ours = blank::strip(&name, &source);
        #[cfg(feature = "swc")]
        let theirs = swc::transform(&name, &source, swc::Mode::StripOnly, false).map(|js| js.code);
        #[cfg(not(feature = "swc"))]
        let theirs: Result<String, Vec<problem::Problem>> = Err(Vec::new());
        let verdict = match (&ours, &theirs) {
            (Ok(a), Ok(b)) if a == b => "same text".to_owned(),
            (Ok(a), Ok(b))
                if a.len() == b.len()
                    && a.chars().zip(b.chars()).all(|(x, y)| x == y || (x == ';' && y == ' ')) =>
            {
                format!(
                    "same text but {} more `;` in place of erased declarations",
                    a.chars().zip(b.chars()).filter(|(x, y)| x != y).count()
                )
            }
            (Ok(a), Ok(b)) => {
                let utf16 = |s: &str| s.lines().map(|l| l.encode_utf16().count()).collect::<Vec<_>>();
                let same_shape = utf16(a) == utf16(b) && utf16(a) == utf16(&source);
                let differing: Vec<String> = a
                    .lines()
                    .zip(b.lines())
                    .enumerate()
                    .filter(|(_, (x, y))| x != y)
                    .take(3)
                    .map(|(n, (x, y))| format!("line {}: oxc `{}` swc `{}`", n + 1, x.trim_end(), y.trim_end()))
                    .collect();
                format!("different text, same lines and UTF-16 lengths: {same_shape}; {}", differing.join("; "))
            }
            (Err(a), Err(_)) => format!("both refuse; oxc: {}", a.first().map(ToString::to_string).unwrap_or_default()),
            (Ok(_), Err(b)) => format!("only swc refuses: {}", b.first().map(ToString::to_string).unwrap_or_default()),
            (Err(a), Ok(_)) => format!("only oxc refuses: {}", a.first().map(ToString::to_string).unwrap_or_default()),
        };
        println!("{name}\t{verdict}");
    }
}

/// Set by `once` before it runs itself on a thread of the asked stack size, so that the thread does not
/// start another one.
static STACK_THREAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The deepest nesting of brackets, braces and parentheses, outside strings, templates and
/// comments: a cheap check before the parser, whose recursion would overflow the stack and abort
/// the process. Regular expressions are not told from division: a `/` in one may only make the
/// depth look smaller or larger by the brackets inside that regular expression.
pub fn max_nesting(source: &str) -> usize {
    let bytes = source.as_bytes();
    let (mut depth, mut deepest, mut i) = (0usize, 0usize, 0usize);
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            quote @ (b'"' | b'\'' | b'`') => {
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    deepest
}

/// `watch <dir> <file> <runs>`: from the write of a file to the event of the system (FSEvents through
/// notify, as the core hears the disk), then to the JavaScript of the file; then whether reading the
/// file alone makes events (docs/decisions/0066: a program of data protection writes attributes).
#[cfg(feature = "watch")]
fn watch(rest: &[&str]) {
    use notify::Watcher as _;
    let dir = std::fs::canonicalize(rest[0]).expect("dir");
    let file = dir.join(rest[1]);
    let runs: usize = rest[2].parse().expect("runs");
    let original = std::fs::read_to_string(&file).expect("file");
    let (send, receive) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event {
            let _ = send.send((Instant::now(), event));
        }
    })
    .expect("watcher");
    watcher.watch(&dir, notify::RecursiveMode::Recursive).expect("watch");
    std::thread::sleep(Duration::from_millis(500));
    while receive.try_recv().is_ok() {}
    let mut heard = Vec::new();
    let mut ready = Vec::new();
    for run in 0..runs {
        let text = format!("{original}\nexport const edit{run} = {run};\n");
        let start = Instant::now();
        std::fs::write(&file, &text).expect("write");
        let Ok((at, _)) = receive.recv_timeout(Duration::from_secs(5)) else {
            println!("run {run}: no event in 5 s");
            continue;
        };
        heard.push(at - start);
        let source = std::fs::read_to_string(&file).expect("read");
        let _ = blank::strip(rest[1], &source).expect("strip");
        ready.push(start.elapsed());
        std::thread::sleep(Duration::from_millis(300));
        while receive.try_recv().is_ok() {}
    }
    std::fs::write(&file, &original).expect("restore");
    std::thread::sleep(Duration::from_millis(500));
    while receive.try_recv().is_ok() {}
    let (_, heard_median, heard_max) = stats(heard);
    let (_, ready_median, ready_max) = stats(ready);
    println!(
        "write → event: median {} max {} us; write → JavaScript of the file: median {} max {} us ({runs} runs)",
        micros(heard_median),
        micros(heard_max),
        micros(ready_median),
        micros(ready_max)
    );
    let mut events = Vec::new();
    for _ in 0..10 {
        let _ = std::fs::read_to_string(&file).expect("read");
        std::thread::sleep(Duration::from_millis(200));
        while let Ok((_, event)) = receive.try_recv() {
            events.push(format!("{:?}", event.kind));
        }
    }
    std::thread::sleep(Duration::from_secs(1));
    while let Ok((_, event)) = receive.try_recv() {
        events.push(format!("{:?}", event.kind));
    }
    println!("10 reads of the file without writes: {} events {:?}", events.len(), events);
}

/// `freeze <dir> <entry>`: the modules of a plugin to bytecode and run from it (PL-21): what an error
/// at run time says in a frozen plugin, with and without the debug information.
fn freeze(dir: &Path, entry: &str) {
    for (label, how) in [("oxc-blank", How::OxcBlank), ("oxc + map", How::Oxc)] {
        let built = graph::build(dir, entry, how).unwrap_or_else(|problems| panic!("{problems:?}"));
        let js_bytes: usize = built.graph.modules.values().map(String::len).sum();
        for strip_debug in [false, true] {
            let frozen = engine::freeze(&built.graph, strip_debug).expect("freeze");
            let bytes: usize = frozen.values().map(Vec::len).sum();
            let thrown = engine::run_with(&built.graph, &frozen, entry, Some("run")).expect_err("it throws");
            let places: Vec<String> = thrown
                .frames
                .iter()
                .map(|frame| match built
                    .graph
                    .modules
                    .get(&frame.file)
                    .and_then(|js| position::of_engine(js, frame.line, frame.column))
                {
                    Some(at) => {
                        let at = match built.maps.get(&frame.file) {
                            Some(map) => map_back(map, at).map_or("?".to_owned(), |at| format!("{at} (by the map)")),
                            None => at.to_string(),
                        };
                        format!("{}:{}", frame.file, at)
                    }
                    None => format!("{}:{}:{} (as the engine says)", frame.file, frame.line, frame.column),
                })
                .collect();
            println!(
                "{label}, strip_debug {strip_debug}: JavaScript {js_bytes} B, bytecode {bytes} B; {}: {}; stack: {}",
                thrown.name,
                thrown.message,
                if places.is_empty() { thrown.stack.trim().replace('\n', " | ") } else { places.join(" ← ") }
            );
        }
    }
}
