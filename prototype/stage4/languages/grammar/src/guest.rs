//! Variant A': the grammar together with the runtime of tree-sitter and the highlight query in one WASM module
//! (`guest/highlight.c`), run by the wasmtime 51 of the plugin host with epochs and a memory limit. The editor
//! would get the spans as data through an `InputHighlighter` of its own (`EditorState::set_highlighter_factory`
//! of gpui-kit, public): no code of the plugin runs natively, and a grammar that never returns is stopped.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use wasmtime::{
    Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

/// One tick of the epoch: the deadlines below are counted in them.
const TICK: Duration = Duration::from_millis(1);
/// What a call may take: a parse of a large file is well under it.
const CALL_TICKS: u64 = 1_000;
/// The memory of one instance.
const MEMORY: usize = 256 << 20;

pub struct Host {
    engine: Engine,
    stop: Arc<AtomicBool>,
}

impl Host {
    pub fn new() -> Self {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).expect("an engine with epochs");
        let stop = Arc::new(AtomicBool::new(false));
        let ticker = engine.clone();
        let stopped = stop.clone();
        std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(TICK);
                ticker.increment_epoch();
            }
        });
        Self { engine, stop }
    }

    pub fn compile(&self, bytes: &[u8]) -> Module {
        Module::new(&self.engine, bytes).expect("the module of the guest compiles")
    }

    pub fn instantiate(&self, module: &Module, query: &str) -> Guest {
        let limits = StoreLimitsBuilder::new()
            .memory_size(MEMORY)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&self.engine, limits);
        store.limiter(|limits: &mut StoreLimits| limits);
        store.set_epoch_deadline(CALL_TICKS);
        let mut linker = Linker::new(&self.engine);
        // The guest gets no system: every import of wasi-libc traps if it is ever called.
        linker.define_unknown_imports_as_traps(module).expect("traps");
        let instance = linker.instantiate(&mut store, module).expect("an instance");
        if let Ok(initialize) = instance.get_typed_func::<(), ()>(&mut store, "_initialize") {
            initialize.call(&mut store, ()).expect("_initialize");
        }
        let mut guest = Guest::new(store, instance);
        let source = guest.write(query.as_bytes());
        let started = guest.start.call(&mut guest.store, (source, query.len() as u32));
        assert_eq!(started.expect("start"), 0, "the query of gpui-kit in the guest");
        guest
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct Guest {
    store: Store<StoreLimits>,
    memory: Memory,
    buffer: TypedFunc<u32, u32>,
    start: TypedFunc<(u32, u32), u32>,
    edit: TypedFunc<(u32, u32, u32, u32, u32, u32, u32, u32, u32), ()>,
    parse: TypedFunc<(u32, u32), u32>,
    highlight: TypedFunc<(u32, u32), u32>,
    spans: TypedFunc<(), u32>,
    node_count: TypedFunc<(), u32>,
}

impl Guest {
    fn new(mut store: Store<StoreLimits>, instance: Instance) -> Self {
        let memory = instance.get_memory(&mut store, "memory").expect("memory");
        macro_rules! func {
            ($name:literal) => {
                instance.get_typed_func(&mut store, $name).expect($name)
            };
        }
        Self {
            memory,
            buffer: func!("buffer"),
            start: func!("start"),
            edit: func!("edit"),
            parse: func!("parse"),
            highlight: func!("highlight"),
            spans: func!("spans"),
            node_count: func!("node_count"),
            store,
        }
    }

    fn write(&mut self, bytes: &[u8]) -> u32 {
        self.store.set_epoch_deadline(CALL_TICKS);
        let pointer = self.buffer.call(&mut self.store, bytes.len() as u32).expect("buffer");
        self.memory.write(&mut self.store, pointer as usize, bytes).expect("in memory");
        pointer
    }

    /// The whole text, with the edits given before it applied to the old tree.
    pub fn parse(&mut self, text: &str) -> wasmtime::Result<()> {
        let pointer = self.write(text.as_bytes());
        self.store.set_epoch_deadline(CALL_TICKS);
        let parsed = self.parse.call(&mut self.store, (pointer, text.len() as u32))?;
        assert_eq!(parsed, 1, "a tree");
        Ok(())
    }

    pub fn edit(&mut self, edit: tree_sitter::InputEdit) {
        let to_u32 = |value: usize| value as u32;
        self.store.set_epoch_deadline(CALL_TICKS);
        let arguments = (
            to_u32(edit.start_byte),
            to_u32(edit.old_end_byte),
            to_u32(edit.new_end_byte),
            to_u32(edit.start_position.row),
            to_u32(edit.start_position.column),
            to_u32(edit.old_end_position.row),
            to_u32(edit.old_end_position.column),
            to_u32(edit.new_end_position.row),
            to_u32(edit.new_end_position.column),
        );
        self.edit.call(&mut self.store, arguments).expect("edit");
    }

    /// The spans of the captures in a range: start, end and the index of the capture each.
    pub fn highlight(&mut self, range: std::ops::Range<usize>) -> Vec<[u32; 3]> {
        self.store.set_epoch_deadline(CALL_TICKS);
        let count = self.highlight.call(&mut self.store, (range.start as u32, range.end as u32));
        let count = count.expect("highlight") as usize;
        let pointer = self.spans.call(&mut self.store, ()).expect("spans") as usize;
        let mut bytes = vec![0; count * 12];
        self.memory.read(&self.store, pointer, &mut bytes).expect("spans in memory");
        let numbers = bytes.chunks_exact(4).map(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]));
        let numbers: Vec<u32> = numbers.collect();
        numbers.chunks_exact(3).map(|span| [span[0], span[1], span[2]]).collect()
    }

    pub fn node_count(&mut self) -> u32 {
        self.node_count.call(&mut self.store, ()).expect("node_count")
    }

    pub fn memory_kib(&self) -> usize {
        self.memory.data_size(&self.store) / 1024
    }
}

/// The numbers of variant A' for the report.
pub fn measure(dir: &Path, runs: usize, text: &str, query: &str, native_captures: usize, native_nodes: usize) {
    let host = Host::new();
    let bytes = std::fs::read(dir.join("guest-javascript.wasm")).expect("guest-javascript.wasm");
    println!("A': guest-javascript.wasm {} KiB", bytes.len() / 1024);
    let mut compile = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        let module = host.compile(&bytes);
        compile.push(start.elapsed());
        drop(module);
    }
    crate::report("A': compile the module (Cranelift, wasmtime 51)", &compile);
    let module = host.compile(&bytes);
    let mut instantiate = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        let guest = host.instantiate(&module, query);
        instantiate.push(start.elapsed());
        drop(guest);
    }
    crate::report("A': an instance with the query of gpui-kit", &instantiate);

    let mut guest = host.instantiate(&module, query);
    let mut full = Vec::new();
    let mut fresh = host.instantiate(&module, query);
    for _ in 0..runs {
        let mut once = host.instantiate(&module, query);
        let start = Instant::now();
        once.parse(text).expect("a parse");
        full.push(start.elapsed());
    }
    fresh.parse(text).expect("a parse");
    crate::report("A': full parse of 10 000 lines in the guest", &full);
    assert_eq!(fresh.node_count() as usize, native_nodes, "the same tree as the native grammar");

    let start = Instant::now();
    let spans = fresh.highlight(0..text.len());
    let whole = start.elapsed();
    assert_eq!(spans.len(), native_captures, "the same captures as natively");
    println!("A': captures of the whole text {} in {whole:.2?}", spans.len());
    println!("A': memory of the instance after the parse {} KiB", fresh.memory_kib());

    // Typing: an edit, the whole text into the guest, a parse with the old tree, the captures of a screen.
    guest.parse(text).expect("a parse");
    let middle = text.len() / 2;
    let at = middle + text[middle..].find("value").expect("a name");
    let mut current = text.to_owned();
    let mut typing = Vec::new();
    for run in 0..runs {
        let row = current[..at].matches('\n').count();
        let column = at - current[..at].rfind('\n').map_or(0, |line| line + 1);
        current.insert(at, 'x');
        let start = Instant::now();
        guest.edit(tree_sitter::InputEdit {
            start_byte: at,
            old_end_byte: at,
            new_end_byte: at + 1,
            start_position: tree_sitter::Point::new(row, column),
            old_end_position: tree_sitter::Point::new(row, column),
            new_end_position: tree_sitter::Point::new(row, column + 1),
        });
        guest.parse(&current).expect("a parse");
        let screen = at.saturating_sub(3_000)..(at + 3_000).min(current.len());
        let spans = guest.highlight(screen);
        typing.push(start.elapsed());
        assert!(!spans.is_empty(), "run {run}");
    }
    crate::report("A': a typed character: edit + text + parse + captures of 100 lines", &typing);
    drop(guest);
    drop(fresh);

    // A grammar that never returns, with a deadline of 100 ticks.
    let hang = std::fs::read(dir.join("guest-javascript-hang.wasm")).expect("guest-javascript-hang.wasm");
    let module = host.compile(&hang);
    let mut guest = host.instantiate(&module, query);
    let start = Instant::now();
    guest.store.set_epoch_deadline(100);
    const SNOW: &str = "let s = `snow \u{2603}`;\n";
    let pointer = guest.write(SNOW.as_bytes());
    guest.store.set_epoch_deadline(100);
    let parsed = guest.parse.call(&mut guest.store, (pointer, SNOW.len() as u32));
    let elapsed = start.elapsed();
    match parsed {
        Ok(_) => println!("A': the scanner that never returns returned?"),
        Err(error) => println!(
            "A': the scanner that never returns is stopped after {elapsed:.2?} (deadline 100 ticks of 1 ms): {}",
            error.root_cause()
        ),
    }
    // The same store again: is it usable after the trap? The instance is thrown away in the host anyway.
    let mut again = host.instantiate(&module, query);
    again.parse("let a = 1;\n").expect("a new instance parses");
    println!("A': a new instance of the same module parses after it");
}
