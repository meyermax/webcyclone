//! Probe of stage 4, step 1 (PL-11, SEC-1, AR-5): a tree-sitter grammar compiled to WASM, loaded by the
//! `WasmStore` of tree-sitter 0.26.13 (wasmtime 36 inside), in one process with the wasmtime 51 of the plugin
//! host, and handed to the highlighter of gpui-kit through `LanguageRegistry::register_parser_factory`.
//!
//! `cargo run --release -- <grammars dir> [runs]`; the grammars come from `build-grammars.sh`.
//! What is measured and printed:
//!
//! 1. the cost of loading a grammar: a new engine, a store, `load_language` (compiled by Cranelift);
//! 2. the cost of a parser for a loaded grammar: a store of its own and the instance of the module in it —
//!    what the factory pays every time gpui-kit asks for a parser;
//! 3. a full parse of a file of 10 000 lines and a parse after an edit, native grammar against WASM;
//! 4. the memory of a store with the grammar in it;
//! 5. that the highlighter of gpui-kit gives the same colours with the WASM grammar as with the native one;
//! 6. that wasmtime 51 runs a module in the same process.

#[cfg(feature = "wasm-grammar")]
mod guest;

#[cfg(feature = "wasm-grammar")]
use std::{
    path::PathBuf,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

#[cfg(feature = "wasm-grammar")]
use gpui_kit::component::highlighter::{GrammarConfig, LanguageRegistry};
use gpui_kit::component::highlighter::{HighlightTheme, SyntaxHighlighter};
use tree_sitter::{Language, Parser};
#[cfg(feature = "wasm-grammar")]
use tree_sitter::{InputEdit, Point, Query, QueryCursor, StreamingIterator, WasmStore};

#[cfg(not(feature = "wasm-grammar"))]
fn main() {
    // The same dependencies in use, without `WasmStore`: what the loader of WASM grammars adds.
    wasmtime_51_runs_a_module();
    let text = javascript_text(10_000);
    let language: Language = tree_sitter_javascript::LANGUAGE.into();
    let tree = native_parser(&language).parse(&text, None).unwrap();
    let rope = ropey::Rope::from_str(&text);
    let mut native = SyntaxHighlighter::new("javascript");
    native.update(None, &rope, None);
    let styles = native.styles(&(0..text.len()), &*HighlightTheme::default_dark());
    println!("without wasm grammars: {} nodes, {} styles", count_nodes(&tree), styles.len());
}

#[cfg(feature = "wasm-grammar")]
fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("the directory of the grammars"));
    let runs: usize = args.next().map_or(11, |runs| runs.parse().expect("a number of runs"));
    println!("runs: {runs}, load: {}", load_average());

    let javascript_wasm = std::fs::read(dir.join("javascript.wasm")).expect("javascript.wasm");
    let json_wasm = std::fs::read(dir.join("json.wasm")).expect("json.wasm");
    println!(
        "sizes: javascript.wasm {} KiB, json.wasm {} KiB",
        javascript_wasm.len() / 1024,
        json_wasm.len() / 1024
    );

    wasmtime_51_runs_a_module();

    // 1. Loading.
    let mut engine_times = Vec::new();
    let mut store_times = Vec::new();
    let mut load_times = Vec::new();
    let mut load_json_times = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        let engine = tree_sitter::wasmtime::Engine::default();
        engine_times.push(start.elapsed());
        let start = Instant::now();
        let mut store = WasmStore::new(&engine).expect("a store");
        store_times.push(start.elapsed());
        let start = Instant::now();
        store.load_language("javascript", &javascript_wasm).expect("the grammar loads");
        load_times.push(start.elapsed());
        let start = Instant::now();
        store.load_language("json", &json_wasm).expect("the grammar loads");
        load_json_times.push(start.elapsed());
    }
    report("engine", &engine_times);
    report("store", &store_times);
    report("load_language javascript (compile)", &load_times);
    report("load_language json (compile)", &load_json_times);

    // The grammar the rest uses, loaded once.
    let engine = tree_sitter::wasmtime::Engine::default();
    let mut loader = WasmStore::new(&engine).expect("a store");
    let wasm_javascript = loader.load_language("javascript", &javascript_wasm).expect("loads");
    let wasm_json = loader.load_language("json", &json_wasm).expect("loads");
    assert!(wasm_javascript.is_wasm());
    let native_javascript: Language = tree_sitter_javascript::LANGUAGE.into();
    let native_json: Language = tree_sitter_json::LANGUAGE.into();

    // 2. A parser of a loaded grammar.
    let mut parser_times = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        let parser = wasm_parser(&engine, &wasm_javascript);
        parser_times.push(start.elapsed());
        drop(parser);
    }
    report("parser with a store of its own (factory)", &parser_times);

    // 3. Parsing.
    let javascript = javascript_text(10_000);
    let json = json_text(10_000);
    println!(
        "texts: javascript {} lines {} KiB, json {} lines {} KiB",
        javascript.lines().count(),
        javascript.len() / 1024,
        json.lines().count(),
        json.len() / 1024
    );
    let native = parse_times(&mut native_parser(&native_javascript), &javascript, runs);
    let wasm = parse_times(&mut wasm_parser(&engine, &wasm_javascript), &javascript, runs);
    report("javascript full parse, native", &native.0);
    report("javascript full parse, wasm", &wasm.0);
    report("javascript parse after an edit, native", &native.1);
    report("javascript parse after an edit, wasm", &wasm.1);
    let native = parse_times(&mut native_parser(&native_json), &json, runs);
    let wasm = parse_times(&mut wasm_parser(&engine, &wasm_json), &json, runs);
    report("json full parse, native", &native.0);
    report("json full parse, wasm", &wasm.0);
    report("json parse after an edit, native", &native.1);
    report("json parse after an edit, wasm", &wasm.1);

    // The trees are the same.
    let native_tree = native_parser(&native_javascript).parse(&javascript, None).unwrap();
    let wasm_tree = wasm_parser(&engine, &wasm_javascript).parse(&javascript, None).unwrap();
    assert_eq!(native_tree.root_node().to_sexp(), wasm_tree.root_node().to_sexp());
    assert!(!wasm_tree.root_node().has_error());
    println!("trees: the same s-expression, {} nodes", count_nodes(&wasm_tree));

    // A query over a tree of the WASM grammar runs natively.
    let highlights = LanguageRegistry::singleton()
        .language("javascript")
        .expect("gpui-kit bundles javascript")
        .highlights;
    let query_native = Query::new(&native_javascript, &highlights).expect("the query of gpui-kit");
    let query_wasm = Query::new(&wasm_javascript, &highlights).expect("the query on the wasm grammar");
    let captures_native = count_captures(&query_native, &native_tree, &javascript);
    let captures_wasm = count_captures(&query_wasm, &wasm_tree, &javascript);
    assert_eq!(captures_native, captures_wasm);
    println!("query of gpui-kit: {captures_wasm} captures with either grammar");

    // 4. Memory.
    memory(&engine, &wasm_javascript);

    // Variant A': all of it inside one module of the host. The C API of tree-sitter leaves the predicates of a
    // query (`#match?`, `#eq?`) to its caller, the guest has none: both sides take the query without them.
    let bare = without_predicates(&highlights);
    let bare_native = Query::new(&native_javascript, &bare).expect("the query without predicates");
    let bare_captures = count_captures(&bare_native, &native_tree, &javascript);
    println!("query without predicates: {bare_captures} captures natively");
    guest::measure(&dir, runs, &javascript, &bare, bare_captures, count_nodes(&native_tree));

    // 5. The highlighter of gpui-kit.
    highlighter_of_gpui_kit(&engine, &wasm_javascript, &javascript);

    // 6. A grammar that never returns. Last: its thread spins until the process ends.
    if let Ok(hang) = std::fs::read(dir.join("javascript-hang.wasm")) {
        interruption(&hang);
    }
}

/// Whether a parse with a grammar whose scanner never returns can be stopped: by the progress callback of
/// tree-sitter, by the epochs of wasmtime 36.
#[cfg(feature = "wasm-grammar")]
fn interruption(hang: &[u8]) {
    const TEXT: &str = "let a = 1;\nlet s = `snow \u{2603}`;\n";

    // Epochs on: tree-sitter never sets a deadline of its stores, so a store starts at its deadline.
    let mut config = tree_sitter::wasmtime::Config::new();
    config.epoch_interruption(true);
    let engine = tree_sitter::wasmtime::Engine::new(&config).expect("an engine with epochs");
    let loaded = WasmStore::new(&engine).and_then(|mut store| store.load_language("javascript", hang));
    match loaded {
        Err(error) => println!("epochs on: the grammar does not load: {error}"),
        Ok(language) => {
            let mut parser = Parser::new();
            let set = parser.set_wasm_store(WasmStore::new(&engine).expect("a store"));
            let set = set.and_then(|()| parser.set_language(&language));
            let tree = set.ok().and_then(|()| parser.parse("let a = 1;\n", None));
            println!(
                "epochs on: set_language {}, a parse without a snowman: {}",
                if parser.language().is_some() { "ok" } else { "refused" },
                match tree {
                    Some(tree) if !tree.root_node().has_error() => "a tree",
                    Some(_) => "a tree with errors",
                    None => "no tree",
                }
            );
        }
    }

    // Epochs off, as tree-sitter makes its stores: the progress callback is the only way to stop a parse.
    let engine = tree_sitter::wasmtime::Engine::default();
    let language = WasmStore::new(&engine)
        .and_then(|mut store| store.load_language("javascript", hang))
        .expect("the grammar loads");
    let (sender, receiver) = std::sync::mpsc::channel();
    let started = Instant::now();
    std::thread::spawn(move || {
        let mut parser = wasm_parser(&engine, &language);
        let mut progress = |_: &tree_sitter::ParseState| {
            if started.elapsed() > Duration::from_millis(100) {
                std::ops::ControlFlow::Break(())
            } else {
                std::ops::ControlFlow::Continue(())
            }
        };
        let options = tree_sitter::ParseOptions::new().progress_callback(&mut progress);
        let tree = parser.parse_with_options(&mut |offset, _| &TEXT.as_bytes()[offset.min(TEXT.len())..], None, Some(options));
        let _ = sender.send(tree.is_some());
    });
    match receiver.recv_timeout(Duration::from_secs(3)) {
        Ok(tree) => println!("a scanner that never returns: the parse ended after {:?}, tree: {tree}", started.elapsed()),
        Err(_) => println!(
            "a scanner that never returns: the parse with a progress callback of 100 ms still runs after {:?}; its thread is lost",
            started.elapsed()
        ),
    }
}

fn native_parser(language: &Language) -> Parser {
    let mut parser = Parser::new();
    parser.set_language(language).expect("the native grammar");
    parser
}

#[cfg(feature = "wasm-grammar")]
/// What the factory of gpui-kit gives: a parser with a store of its own; the module of the grammar is compiled
/// already and only instantiated in the store.
fn wasm_parser(engine: &tree_sitter::wasmtime::Engine, language: &Language) -> Parser {
    let mut parser = Parser::new();
    parser.set_wasm_store(WasmStore::new(engine).expect("a store")).expect("the store");
    parser.set_language(language).expect("the wasm grammar in the store");
    parser
}

#[cfg(feature = "wasm-grammar")]
/// A full parse, then an edit in the middle (a character typed into a name) and a parse with the old tree.
fn parse_times(parser: &mut Parser, text: &str, runs: usize) -> (Vec<Duration>, Vec<Duration>) {
    let mut full = Vec::new();
    let mut edited = Vec::new();
    let middle = text.len() / 2;
    let at = middle + text[middle..].find("value").expect("a name in the middle");
    let mut changed = String::with_capacity(text.len() + 1);
    changed.push_str(&text[..at]);
    changed.push('x');
    changed.push_str(&text[at..]);
    let row = text[..at].matches('\n').count();
    let column = at - text[..at].rfind('\n').map_or(0, |line| line + 1);
    let edit = InputEdit {
        start_byte: at,
        old_end_byte: at,
        new_end_byte: at + 1,
        start_position: Point::new(row, column),
        old_end_position: Point::new(row, column),
        new_end_position: Point::new(row, column + 1),
    };
    for _ in 0..runs {
        let start = Instant::now();
        let mut tree = parser.parse(text, None).expect("a tree");
        full.push(start.elapsed());
        tree.edit(&edit);
        let start = Instant::now();
        let tree = parser.parse(&changed, Some(&tree)).expect("a tree");
        edited.push(start.elapsed());
        assert!(!tree.root_node().has_error());
    }
    (full, edited)
}

fn count_nodes(tree: &tree_sitter::Tree) -> usize {
    let mut cursor = tree.walk();
    let mut count = 0;
    loop {
        count += 1;
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return count;
            }
        }
    }
}

#[cfg(feature = "wasm-grammar")]
fn count_captures(query: &Query, tree: &tree_sitter::Tree, text: &str) -> usize {
    let mut cursor = QueryCursor::new();
    let mut captures = cursor.captures(query, tree.root_node(), text.as_bytes());
    let mut count = 0;
    while captures.next().is_some() {
        count += 1;
    }
    count
}

/// The query without its predicates `(#name? ...)`: the patterns stay, unconditional.
#[cfg(feature = "wasm-grammar")]
fn without_predicates(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let mut rest = query;
    while let Some(at) = rest.find("(#") {
        out.push_str(&rest[..at]);
        let mut depth = 0;
        let mut in_string = false;
        let mut escaped = false;
        let mut end = rest.len();
        for (index, character) in rest[at..].char_indices() {
            match character {
                _ if escaped => escaped = false,
                '\\' if in_string => escaped = true,
                '"' => in_string = !in_string,
                '(' if !in_string => depth += 1,
                ')' if !in_string => {
                    depth -= 1;
                    if depth == 0 {
                        end = at + index + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(feature = "wasm-grammar")]
fn memory(engine: &tree_sitter::wasmtime::Engine, language: &Language) {
    let before = rss_kib();
    let mut parsers = Vec::new();
    for _ in 0..50 {
        parsers.push(wasm_parser(engine, language));
    }
    let after = rss_kib();
    println!(
        "memory: 50 parsers with a store each: {} KiB, {} KiB a store (RSS {} → {} KiB)",
        after - before,
        (after - before) / 50,
        before,
        after
    );
    let text = javascript_text(10_000);
    let before = rss_kib();
    let trees: Vec<_> = parsers.iter_mut().take(10).map(|parser| parser.parse(&text, None).unwrap()).collect();
    let after = rss_kib();
    println!(
        "memory: 10 trees of 10 000 lines through the stores: {} KiB, {} KiB a parse",
        after - before,
        (after - before) / 10
    );
    drop(trees);
    drop(parsers);
}

#[cfg(feature = "wasm-grammar")]
/// gpui-kit 0.11.0: a language of its registry without a grammar of its own and a factory that gives a
/// parser of the WASM grammar. The colours are compared with the bundled `javascript`.
fn highlighter_of_gpui_kit(engine: &tree_sitter::wasmtime::Engine, language: &Language, text: &str) {
    const NAME: &str = "plugin-javascript";
    let registry = LanguageRegistry::singleton();
    let bundled = registry.language("javascript").expect("bundled");
    let mut config = GrammarConfig::plain(NAME);
    config.highlights = bundled.highlights.clone();
    config.injections = bundled.injections.clone();
    config.locals = bundled.locals.clone();
    registry.register(NAME, &config);
    let engine = engine.clone();
    let language = language.clone();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = calls.clone();
    registry.register_parser_factory(
        NAME,
        Arc::new(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut parser = Parser::new();
            parser.set_wasm_store(WasmStore::new(&engine)?)?;
            Ok((parser, language.clone()))
        }),
    );

    let rope = ropey::Rope::from_str(text);
    let theme = HighlightTheme::default_dark();
    let start = Instant::now();
    let mut wasm = SyntaxHighlighter::new(NAME);
    let created = start.elapsed();
    let start = Instant::now();
    wasm.update(None, &rope, None);
    let updated = start.elapsed();
    let mut native = SyntaxHighlighter::new("javascript");
    native.update(None, &rope, None);
    assert_eq!(wasm.language().as_ref(), NAME);
    let range = 0..text.len();
    let start = Instant::now();
    let wasm_styles = wasm.styles(&range, &*theme);
    let styled = start.elapsed();
    let native_styles = native.styles(&range, &*theme);
    assert_eq!(wasm_styles, native_styles, "the same colours");
    assert!(wasm_styles.len() > 1000);
    println!(
        "gpui-kit highlighter: the same {} styles; new {:?}, update {:?}, styles {:?}, factory called {} times",
        wasm_styles.len(),
        created,
        updated,
        styled,
        calls.load(std::sync::atomic::Ordering::Relaxed)
    );
}

/// The runtime of the plugin host in the same process: a module that returns 42.
fn wasmtime_51_runs_a_module() {
    // (module (func (export "f") (result i32) i32.const 42))
    const MODULE: [u8; 34] = [
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic, version
        0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f, // type: () -> i32
        0x03, 0x02, 0x01, 0x00, // function 0 of type 0
        0x07, 0x05, 0x01, 0x01, 0x66, 0x00, 0x00, // export "f"
        0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, 0x2a, 0x0b, // i32.const 42
    ];
    let engine = wasmtime::Engine::default();
    let module = wasmtime::Module::new(&engine, MODULE).expect("a module for wasmtime 51");
    let mut store = wasmtime::Store::new(&engine, ());
    let instance = wasmtime::Instance::new(&mut store, &module, &[]).expect("an instance");
    let f = instance.get_typed_func::<(), i32>(&mut store, "f").expect("f");
    assert_eq!(f.call(&mut store, ()).expect("a call"), 42);
    println!("wasmtime 51 in the same process: f() = 42");
}

fn javascript_text(lines: usize) -> String {
    const BLOCK: &str = r#"// A block of the probe: classes, functions, templates, regular expressions, JSX.
export class Account extends Base {
  #balance = 0;
  constructor(owner, value = 0) {
    super(owner);
    this.#balance = value;
  }
  get balance() {
    return this.#balance;
  }
  deposit(amount) {
    if (!(amount > 0)) throw new RangeError(`bad amount: ${amount}`);
    this.#balance += amount;
    return this;
  }
}
const pattern = /^[a-z]+(?:-[a-z0-9]+)*$/i;
async function load(url, { retries = 3, ...options } = {}) {
  for (let attempt = 0; attempt < retries; attempt++) {
    const response = await fetch(url, options);
    if (response.ok) return response.json();
  }
  return null;
}
const view = <Panel title="Accounts">{items.map((item) => <Row key={item.id} {...item} />)}</Panel>;
"#;
    let block_lines = BLOCK.lines().count();
    let mut text = String::new();
    let mut count = 0;
    while count + block_lines <= lines {
        text.push_str(BLOCK);
        count += block_lines;
    }
    while count < lines {
        text.push_str("let value = 1;\n");
        count += 1;
    }
    text
}

#[cfg(feature = "wasm-grammar")]
fn json_text(lines: usize) -> String {
    let mut text = String::from("[\n");
    let mut count = 1;
    let mut index = 0;
    while count + 7 < lines {
        if index > 0 {
            text.push_str(",\n");
        } else {
            text.push('\n');
        }
        text.push_str(&format!(
            "  {{\n    \"id\": {index},\n    \"name\": \"item {index}\",\n    \"value\": {}.5,\n    \"tags\": [\"a\", \"b\"],\n    \"active\": {}\n  }}",
            index * 3,
            index % 2 == 0
        ));
        count += 7;
        index += 1;
    }
    text.push_str("\n]\n");
    text
}

#[cfg(feature = "wasm-grammar")]
fn report(what: &str, samples: &[Duration]) {
    let mut sorted = samples.to_vec();
    sorted.sort();
    let median = sorted[sorted.len() / 2];
    let worst = sorted[sorted.len() - 1];
    println!("{what}: median {median:.2?}, worst {worst:.2?} ({} runs)", sorted.len());
}

#[cfg(feature = "wasm-grammar")]
fn rss_kib() -> u64 {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&output.stdout).trim().parse().expect("rss")
}

#[cfg(feature = "wasm-grammar")]
fn load_average() -> String {
    let output = Command::new("sysctl").args(["-n", "vm.loadavg"]).output().expect("sysctl");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}
