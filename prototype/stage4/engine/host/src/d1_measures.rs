//! The measures of variant D1 (questions 2, 3, 4, 6, 7, 8, 9).

use std::time::{Duration, Instant};

use wasmtime::{Engine, component::Component};

use crate::{
    common::{self, Options, Samples, block_on, ms, rss_kib, sleep},
    d1::{
        self, D1, Instance, Outcome,
        bindings::{
            exports::webcyclone::probe::engine::{Limits, SourceFile},
            webcyclone::probe::{
                commands::Argument,
                documents::{DocumentChange, DocumentEvent},
                text::{Position, Range, TextEdit},
                values::Value,
            },
        },
        default_limits, ready, sample_files,
    },
};

const TICK: Duration = Duration::from_millis(1);
const EVENT: Duration = Duration::from_millis(50);
const COMMAND: Duration = Duration::from_secs(5);

fn options() -> Options {
    Options { cache: true, fuel: false, epochs: true, wasm_stack: 0 }
}

fn sample() -> Vec<SourceFile> {
    sample_files(&common::root().join("plugins/sample"))
}

fn text(value: &str) -> Vec<Argument> {
    vec![Argument { name: "value".into(), value: Value::Text(value.into()) }]
}

/// Question 2: compilation of the module, cold and from the cache; the size of the native code.
pub fn compile() {
    let module = d1::module_path("sync");
    let bytes = std::fs::read(&module).expect("built");
    println!("engine module: {} bytes", bytes.len());
    let mut cold = Samples::default();
    for _ in 0..5 {
        let engine = common::engine(Options { cache: false, ..options() });
        cold.time(|| Component::new(&engine, &bytes).expect("compiles"));
    }
    println!("{}", cold.line("Component::new without cache"));
    let cache = common::scratch().join("cache");
    let _ = std::fs::remove_dir_all(&cache);
    let mut first = Samples::default();
    let engine = common::engine(options());
    first.time(|| Component::new(&engine, &bytes).expect("compiles"));
    println!("{}", first.line("Component::new, cache empty (compiles and writes)"));
    // The cache writes on a thread of its own: give it a moment.
    std::thread::sleep(Duration::from_millis(500));
    let mut hit = Samples::default();
    for _ in 0..10 {
        let engine = common::engine(options());
        hit.time(|| Component::new(&engine, &bytes).expect("loads"));
    }
    println!("{}", hit.line("Component::new from the cache (new Engine each time)"));
    let native = Engine::default().precompile_component(&bytes).expect("precompiles");
    println!("native code of the engine module (Engine::precompile_component): {} bytes", native.len());
    let mut engine_new = Samples::default();
    for _ in 0..10 {
        engine_new.time(|| common::engine(options()));
    }
    println!("{}", engine_new.line("Engine::new"));
}

/// Question 2: activation, from "the plugin is needed" to "ready for a call".
pub fn activate(args: &[String]) {
    let runs: usize = args.first().and_then(|runs| runs.parse().ok()).unwrap_or(100);
    let module = d1::module_path("sync");
    let start = Instant::now();
    let d1 = D1::new(options(), TICK, &module);
    println!("D1::new (engine, compile or cache, linker, instantiate_pre): {}", ms(start.elapsed()));
    d1::print_compile(&d1, &module);
    let files = sample();
    let bytecode = block_on(async {
        let mut instance = d1.instance(256 << 20, default_limits()).await;
        match instance.compile(&files, "main.js").await {
            Outcome::Done(bytecode) => bytecode,
            other => panic!("compile: {}", other.text()),
        }
    });
    let source_bytes: usize = files.iter().map(|file| file.text.len()).sum();
    println!("sample: {} files, {source_bytes} bytes of source, {} bytes of bytecode", files.len(), bytecode.len());
    for (what, from_bytecode) in [("source", false), ("bytecode", true)] {
        let (mut instantiate, mut load, mut total, mut first_call) =
            (Samples::default(), Samples::default(), Samples::default(), Samples::default());
        for _ in 0..runs {
            block_on(async {
                let start = Instant::now();
                let mut instance = d1.instance(256 << 20, default_limits()).await;
                instantiate.add(start.elapsed());
                let loaded = Instant::now();
                let outcome = if from_bytecode {
                    instance.load_bytecode(&bytecode).await
                } else {
                    instance.load_source(&files, "main.js").await
                };
                assert!(matches!(outcome, Outcome::Done(())), "{}", outcome.text());
                load.add(loaded.elapsed());
                total.add(start.elapsed());
                let called = Instant::now();
                let answer = instance.run("noop", &[], COMMAND).await;
                assert!(matches!(answer, Outcome::Done(_)), "{}", answer.text());
                first_call.add(called.elapsed());
            });
        }
        println!("from {what}:");
        println!("  {}", instantiate.line("store + instance + configure"));
        println!("  {}", load.line(&format!("load-{what} (evaluate the modules)")));
        println!("  {}", total.line("ACTIVATION total"));
        println!("  {}", first_call.line("first call run(noop)"));
    }
}

/// Question 2: memory per instance.
pub fn memory() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let files = sample();
    // Warm up: one instance made and dropped, so the first one does not pay for lazy init of the host.
    block_on(async { drop(ready(&d1, &files).await) });
    let base = rss_kib();
    println!("RSS after the engine is compiled: {base} KiB");
    let mut instances: Vec<Instance> = Vec::new();
    for target in [1usize, 10, 50] {
        while instances.len() < target {
            instances.push(block_on(ready(&d1, &files)));
        }
        // Each one has answered a call.
        for instance in &mut instances {
            block_on(instance.run("count", &[], COMMAND));
        }
        let now = rss_kib();
        println!(
            "{target} instances: RSS {now} KiB, +{} KiB, {:.0} KiB per instance",
            now - base,
            (now - base) as f64 / target as f64
        );
    }
    drop(instances);
    println!("all dropped: RSS {} KiB", rss_kib());
}

/// Question 2: the cost of a call there and back, and of a call of the host from JavaScript.
pub fn call() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let mut instance = block_on(ready(&d1, &sample()));
    let mut noop = Samples::default();
    for _ in 0..10_000 {
        noop.time(|| block_on(instance.run("noop", &[], COMMAND)));
    }
    println!("{}", noop.line("run(noop): host → JS → host"));
    let mut echo = Samples::default();
    let args = vec![
        Argument { name: "a".into(), value: Value::Texts(vec!["one".into(), "two".into()]) },
        Argument { name: "b".into(), value: Value::Integer(42) },
    ];
    for _ in 0..10_000 {
        echo.time(|| block_on(instance.run("echo", &args, COMMAND)));
    }
    println!("{}", echo.line("run(echo, 2 arguments) → JSON"));
    let event = DocumentEvent::Changed(DocumentChange {
        path: "src/main.ts".into(),
        previous_version: 1,
        version: 2,
        edits: Some(vec![TextEdit {
            range: Range { start: Position { line: 1, character: 2 }, end: Position { line: 1, character: 5 } },
            new_text: "abc".into(),
        }]),
    });
    let mut events = Samples::default();
    for _ in 0..10_000 {
        events.time(|| block_on(instance.event(&event, EVENT)));
    }
    println!("{}", events.line("event(changed with one edit)"));
    for (what, script) in [
        ("empty loop of 100000", "(() => { let s = 0; for (let i = 0; i < 100000; i++) s += i; return s; })()"),
        (
            "100000 calls of the service answer()",
            "(() => { const a = globalThis.__webcyclone.answer; let s = 0; for (let i = 0; i < 100000; i++) s += a('q').length; return s; })()",
        ),
    ] {
        let mut samples = Samples::default();
        for _ in 0..5 {
            samples.time(|| block_on(instance.eval(script, COMMAND)));
        }
        println!("{}", samples.line(what));
    }
}

/// Question 3, PL-17: one module, separate instances.
pub fn isolation() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let files = sample();
    block_on(async {
        let mut a = ready(&d1, &files).await;
        let mut b = ready(&d1, &files).await;
        println!("A set-global: {}", a.run("set-global", &text("secret of A"), COMMAND).await.text());
        println!("A count: {}", a.run("count", &[], COMMAND).await.text());
        println!("A count: {}", a.run("count", &[], COMMAND).await.text());
        println!("A get-global: {}", a.run("get-global", &[], COMMAND).await.text());
        println!("B get-global: {}", b.run("get-global", &[], COMMAND).await.text());
        println!("B count: {}", b.run("count", &[], COMMAND).await.text());
        println!("B sees the prototype of A? {}", {
            let _ = a.eval("Array.prototype.leak = 'A'; 1", COMMAND).await;
            b.eval("String([].leak)", COMMAND).await.text()
        });
        println!("Same compiled module: {}", Component::same(&d1.component, &d1.component));
    });
}

/// Question 4: the limits, and what is left after them.
pub fn limits() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let files = sample();
    block_on(async {
        for (command, limit) in [("loop", EVENT), ("loop-catch", EVENT), ("loop", COMMAND)] {
            let mut instance = ready(&d1, &files).await;
            let start = Instant::now();
            let outcome = instance.run(command, &[], limit).await;
            let elapsed = start.elapsed();
            let after = instance.run("count", &[], COMMAND).await;
            println!(
                "{command}, limit {}: {} after {}; QuickJS asked {} times; next call: {}",
                ms(limit),
                outcome.text(),
                ms(elapsed),
                instance.store.data().interrupt_checks,
                after.text()
            );
        }
        // Without the interrupt handler of QuickJS: only the epoch stops the code.
        let mut instance = ready(&d1, &files).await;
        let start = Instant::now();
        instance.store.data_mut().soft_deadline = None;
        let outcome = {
            let limit = EVENT;
            let begin = Instant::now();
            instance.store.data_mut().hard_deadline = Some(begin + limit);
            let result = instance
                .bindings
                .webcyclone_probe_command_handler()
                .call_run(&mut instance.store, "loop", &[])
                .await;
            format!("{:?}", result.map_err(|error| d1::trap_text(&error)))
        };
        println!("loop, epoch only, limit 50 ms: {outcome} after {}", ms(start.elapsed()));
        let after = instance.run("count", &[], COMMAND).await;
        println!("  the same instance after the trap: {}", after.text());
        let start = Instant::now();
        let fresh = ready(&d1, &files).await;
        println!("  a new instance with the plugin loaded: {} (dropped: {})", ms(start.elapsed()), fresh.broken);

        for (heap, memory, command) in [
            (0u64, 64usize << 20, "alloc"),
            (0, 64 << 20, "alloc-catch"),
            (48 << 20, 64 << 20, "alloc"),
            (48 << 20, 64 << 20, "alloc-catch"),
        ] {
            let mut instance = d1.instance(memory, Limits { heap_bytes: heap, ..default_limits() }).await;
            let _ = instance.load_source(&files, "main.js").await;
            let start = Instant::now();
            let outcome = instance.run(command, &[], COMMAND).await;
            let elapsed = start.elapsed();
            let after = instance.run("count", &[], COMMAND).await;
            println!(
                "{command}, memory of the instance {} MiB, heap of QuickJS {}: {} after {}; next call: {}",
                memory >> 20,
                if heap == 0 { "no limit".to_string() } else { format!("{} MiB", heap >> 20) },
                outcome.text(),
                ms(elapsed),
                after.text()
            );
        }

        for (stack, command) in [(256u32 << 10, "recurse"), (256 << 10, "recurse-catch"), (2 << 20, "recurse")] {
            let mut instance = d1.instance(256 << 20, Limits { stack_bytes: stack, ..default_limits() }).await;
            let _ = instance.load_source(&files, "main.js").await;
            let outcome = instance.run(command, &[], COMMAND).await;
            let after = instance.run("count", &[], COMMAND).await;
            println!(
                "{command}, stack of QuickJS {} KiB: {}; next call: {}",
                stack >> 10,
                outcome.text(),
                after.text()
            );
        }

        for (response, memory) in [(16u32 << 20, 512usize << 20), (u32::MAX, 512 << 20), (u32::MAX, 128 << 20)] {
            let mut instance =
                d1.instance(memory, Limits { response_bytes: response, ..default_limits() }).await;
            let _ = instance.load_source(&files, "main.js").await;
            let before = rss_kib();
            let start = Instant::now();
            let outcome = instance.run("big", &[], COMMAND).await;
            let elapsed = start.elapsed();
            let after = instance.run("count", &[], COMMAND).await;
            println!(
                "big (100 MiB), response limit {}, memory {} MiB: {} after {}, RSS +{} KiB; next call: {}",
                if response == u32::MAX { "none".to_string() } else { format!("{} MiB", response >> 20) },
                memory >> 20,
                outcome.text(),
                ms(elapsed),
                rss_kib().saturating_sub(before),
                after.text()
            );
        }
    });
}

/// Question 4: how precise the limit is, by the epoch alone and by QuickJS.
pub fn epoch() {
    let module = d1::module_path("sync");
    let files = sample();
    for tick in [Duration::from_millis(1), Duration::from_millis(10)] {
        let d1 = D1::new(options(), tick, &module);
        for (what, soft) in [("interrupt handler of QuickJS", true), ("epoch trap only", false)] {
            let mut late = Samples::default();
            block_on(async {
                for _ in 0..20 {
                    let mut instance = ready(&d1, &files).await;
                    let start = Instant::now();
                    instance.store.data_mut().soft_deadline = soft.then_some(start + EVENT);
                    instance.store.data_mut().hard_deadline =
                        Some(start + EVENT + if soft { d1::GRACE } else { Duration::ZERO });
                    let _ = instance
                        .bindings
                        .webcyclone_probe_command_handler()
                        .call_run(&mut instance.store, "loop", &[])
                        .await;
                    late.add(start.elapsed().saturating_sub(EVENT));
                }
            });
            println!("tick {}, {what}: {}", ms(tick), late.line("late after the limit of 50 ms"));
        }
    }
}

/// Question 4: what epochs and fuel cost the speed of the code.
pub fn fuel() {
    let module = d1::module_path("sync");
    let bytes = std::fs::read(&module).expect("built");
    let script = "(() => { let s = 0; for (let i = 0; i < 20000000; i++) s = (s + i * 7) % 1000003; return s; })()";
    for (what, options) in [
        ("no epochs, no fuel", Options { cache: false, fuel: false, epochs: false, wasm_stack: 0 }),
        ("epochs", Options { cache: false, fuel: false, epochs: true, wasm_stack: 0 }),
        ("fuel", Options { cache: false, fuel: true, epochs: false, wasm_stack: 0 }),
    ] {
        let start = Instant::now();
        let engine = common::engine(options);
        let _ = Component::new(&engine, &bytes).expect("compiles");
        let compile = start.elapsed();
        drop(engine);
        let d1 = D1::new(options, TICK, &module);
        let mut samples = Samples::default();
        block_on(async {
            let mut instance = ready(&d1, &sample()).await;
            for _ in 0..5 {
                let start = Instant::now();
                let outcome = instance.eval(script, Duration::from_secs(60)).await;
                samples.add(start.elapsed());
                assert!(matches!(outcome, Outcome::Done(_)), "{}", outcome.text());
            }
        });
        println!("{what}: compile {}, {}", ms(compile), samples.line("JS loop of 2e7"));
    }
}

/// Question 6: bytecode — how it is made, loaded, what a broken one does.
pub fn bytecode() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let files = sample();
    block_on(async {
        let mut instance = d1.instance(256 << 20, default_limits()).await;
        let start = Instant::now();
        let bytecode = match instance.compile(&files, "main.js").await {
            Outcome::Done(bytecode) => bytecode,
            other => panic!("{}", other.text()),
        };
        println!("compile in the engine: {}, {} bytes", ms(start.elapsed()), bytecode.len());
        let version = instance
            .bindings
            .webcyclone_probe_engine()
            .call_version(&mut instance.store)
            .await
            .expect("version");
        println!("version of the engine: {version}");
        let mut loaded = d1.instance(256 << 20, default_limits()).await;
        println!("load-bytecode: {}", loaded.load_bytecode(&bytecode).await.text());
        println!("  run(hello): {}", loaded.run("hello", &[], COMMAND).await.text());
        println!("  run(throw): {}", loaded.run("throw", &[], COMMAND).await.text());

        // Broken bytecode: one byte flipped at different places, and random bytes over the modules.
        let mut places: Vec<usize> = vec![0, 5, 13, 20, 40, bytecode.len() / 3, bytecode.len() / 2, bytecode.len() - 5];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        for _ in 0..40 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            places.push(24 + (seed as usize) % (bytecode.len() - 24));
        }
        let (mut refused, mut trapped, mut loaded_ok, mut wrong) = (0, 0, 0, 0);
        for place in places {
            let mut broken = bytecode.clone();
            broken[place] ^= 0xff;
            let mut instance = d1.instance(256 << 20, default_limits()).await;
            let outcome = instance.load_bytecode(&broken).await;
            let call = if matches!(outcome, Outcome::Done(())) {
                Some(instance.run("hello", &[], COMMAND).await)
            } else {
                None
            };
            match (&outcome, &call) {
                (Outcome::Failed(_), _) => refused += 1,
                (Outcome::Trap(_), _) | (_, Some(Outcome::Trap(_))) => trapped += 1,
                (Outcome::Done(()), Some(Outcome::Done(text))) if text.starts_with("Hello") => loaded_ok += 1,
                _ => wrong += 1,
            }
            if place < 48 || matches!(outcome, Outcome::Trap(_)) || matches!(call, Some(Outcome::Trap(_))) {
                println!(
                    "  byte {place} flipped: load {}{}",
                    outcome.text(),
                    call.map(|call| format!(", hello: {}", call.text())).unwrap_or_default()
                );
            }
        }
        println!(
            "broken bytecode, 48 places: refused with an error {refused}, trap in the sandbox {trapped}, \
             worked as before {loaded_ok}, other behaviour {wrong}; the host is alive"
        );

        // Forged: the checksum of every module is 0xffffffff, which quickjs-ng takes as "do not check", and a
        // byte of the body is flipped. This is what a hand-made file could do.
        let mut modules = Vec::new();
        let mut at = 12;
        while at < bytecode.len() {
            let length = u32::from_le_bytes(bytecode[at..at + 4].try_into().unwrap()) as usize;
            at += 4 + length;
            let length = u32::from_le_bytes(bytecode[at..at + 4].try_into().unwrap()) as usize;
            modules.push((at + 4, at + 4 + length));
            at += 4 + length;
        }
        let (mut refused, mut trapped, mut same, mut other, mut interrupted) = (0, 0, 0, 0, 0);
        let mut traps = std::collections::BTreeMap::<String, usize>::new();
        let started = Instant::now();
        for trial in 0..300 {
            let mut forged = bytecode.clone();
            for (start, _) in &modules {
                forged[start + 1..start + 5].copy_from_slice(&[0xff; 4]);
            }
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let (start, end) = modules[trial % modules.len()];
            let place = start + 5 + (seed as usize) % (end - start - 5);
            forged[place] ^= 1 << (seed >> 32) % 8;
            let mut instance = d1.instance(64 << 20, default_limits()).await;
            let outcome = instance.load_bytecode(&forged).await;
            let call = match outcome {
                Outcome::Done(()) => Some(instance.run("hello", &[], Duration::from_secs(1)).await),
                _ => None,
            };
            match (&outcome, &call) {
                (Outcome::Trap(trap), _) | (_, Some(Outcome::Trap(trap))) => {
                    trapped += 1;
                    *traps.entry(trap.clone()).or_default() += 1;
                }
                (_, Some(Outcome::Failed(bindings_error)))
                    if format!("{bindings_error:?}").contains("Interrupted") =>
                {
                    interrupted += 1
                }
                (Outcome::Failed(_), _) | (_, Some(Outcome::Failed(_))) => refused += 1,
                (Outcome::Done(()), Some(Outcome::Done(text))) if text.starts_with("Hello") => same += 1,
                _ => other += 1,
            }
        }
        println!(
            "forged bytecode (checksum off), 300 single-bit flips: error {refused}, trap in the sandbox {trapped}, \
             interrupted by the limit {interrupted}, worked as before {same}, other {other}; {} in all; the host is alive",
            ms(started.elapsed())
        );
        for (trap, count) in traps {
            println!("  trap {trap}: {count}");
        }
    });
}

/// Question 7: hot reload.
pub fn reload() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let files = sample();
    let mut new_instance = Samples::default();
    let mut same_instance = Samples::default();
    block_on(async {
        let mut instance = ready(&d1, &files).await;
        for round in 0..50 {
            let version = format!("v{}", round + 2);
            let changed: Vec<SourceFile> = files
                .iter()
                .map(|file| SourceFile {
                    path: file.path.clone(),
                    text: file.text.replace("const VERSION = \"v1\"", &format!("const VERSION = \"{version}\"")),
                })
                .collect();
            // A new instance: the way of the product.
            let start = Instant::now();
            let mut fresh = d1.instance(256 << 20, default_limits()).await;
            let _ = fresh.load_source(&changed, "main.js").await;
            let answer = fresh.run("version", &[], COMMAND).await;
            new_instance.add(start.elapsed());
            assert_eq!(answer.text(), format!("{version:?}"));
            // The same instance, a new runtime of QuickJS inside it.
            let start = Instant::now();
            let _ = instance.load_source(&changed, "main.js").await;
            let answer = instance.run("version", &[], COMMAND).await;
            same_instance.add(start.elapsed());
            assert_eq!(answer.text(), format!("{version:?}"));
        }
    });
    println!("{}", new_instance.line("new text → new instance → run(version) answers the new version"));
    println!("{}", same_instance.line("new text → same instance, new runtime → run(version)"));
}

/// Question 8: errors and the log.
pub fn errors() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let files = sample();
    block_on(async {
        let mut instance = ready(&d1, &files).await;
        println!("throw: {}", instance.run("throw", &[], COMMAND).await.text());
        println!("throw-api: {}", instance.run("throw-api", &[], COMMAND).await.text());
        println!("unknown: {}", instance.run("nothing", &[], COMMAND).await.text());
        println!("log: {}", instance.run("log", &[], COMMAND).await.text());
        println!("hello: {}", instance.run("hello", &[], COMMAND).await.text());
        let event = DocumentEvent::Changed(DocumentChange {
            path: "src/a.ts".into(),
            previous_version: 3,
            version: 5,
            edits: None,
        });
        println!("event(changed, no edits): {}", instance.event(&event, EVENT).await.text());
        println!("last-event: {}", instance.run("last-event", &[], COMMAND).await.text());
        println!("echo: {}", instance.run("echo", &text("x"), COMMAND).await.text());
        for line in &instance.store.data().log {
            println!("host log ← {line}");
        }
        let mut broken = d1.instance(256 << 20, default_limits()).await;
        let syntax = vec![SourceFile { path: "main.js".into(), text: "export function run( {".into() }];
        println!("syntax error: {}", broken.load_source(&syntax, "main.js").await.text());
        let missing = vec![SourceFile { path: "main.js".into(), text: "import { x } from './nope.js';".into() }];
        println!("missing import: {}", broken.load_source(&missing, "main.js").await.text());
        let outside = vec![SourceFile { path: "main.js".into(), text: "import { x } from '../../etc/passwd';".into() }];
        println!("import outside: {}", broken.load_source(&outside, "main.js").await.text());
        let npm = vec![SourceFile { path: "main.js".into(), text: "import x from 'lodash';".into() }];
        println!("bare import: {}", broken.load_source(&npm, "main.js").await.text());
        let top = vec![SourceFile { path: "main.js".into(), text: "\n\nthrow new RangeError('at the top');".into() }];
        println!("throw at load: {}", broken.load_source(&top, "main.js").await.text());
    });
}

/// Question 4: recursion — which stack ends first: the one of QuickJS (a `RangeError` the plugin may catch),
/// the stack of wasmtime (a trap) or the shadow stack in the linear memory.
pub fn stack() {
    let module = d1::module_path("sync");
    let files = sample();
    for wasm_stack in [0usize, 2 << 20, 8 << 20] {
        let d1 = D1::new(Options { wasm_stack, ..options() }, TICK, &module);
        for quickjs_stack in [64u32 << 10, 256 << 10, 900 << 10] {
            block_on(async {
                let mut instance =
                    d1.instance(256 << 20, Limits { stack_bytes: quickjs_stack, ..default_limits() }).await;
                let _ = instance.load_source(&files, "main.js").await;
                let depth = instance
                    .eval("(() => { let d = 0; const f = () => { d++; f(); }; try { f(); } catch (e) { return `${d} ${e}`; } })()", COMMAND)
                    .await;
                let caught = instance.run("recurse-catch", &[], COMMAND).await;
                let after = if instance.broken { "-".to_string() } else { instance.run("count", &[], COMMAND).await.text() };
                println!(
                    "wasm stack {} KiB, QuickJS stack {} KiB: depth {}; recurse-catch {}; next call {}",
                    if wasm_stack == 0 { 512 } else { wasm_stack >> 10 },
                    quickjs_stack >> 10,
                    depth.text(),
                    caught.text(),
                    after
                );
            });
        }
    }
}

/// Question 5 (a): the host drops a call; a plugin that computes gives the thread back at every tick.
pub fn drop_call() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    let files = sample();
    block_on(async {
        // Dropped while the fiber waits for the slow service.
        let mut instance = ready(&d1, &files).await;
        let start = Instant::now();
        let first = futures_lite::future::or(
            async { Some(instance.run("hello", &[], COMMAND).await) },
            async {
                sleep(Duration::from_millis(30)).await;
                None
            },
        )
        .await;
        println!("hello dropped at 30 ms: {:?} after {}", first.map(|outcome| outcome.text()), ms(start.elapsed()));
        println!("  next call on the same instance: {}", instance.run("count", &[], COMMAND).await.text());
        println!("  hello on it: {}", instance.run("hello", &[], COMMAND).await.text());

        // Dropped while the plugin computes: with a yield at every tick the future returns `Pending`.
        let mut instance = ready(&d1, &files).await;
        instance.store.data_mut().yield_on_tick = true;
        let start = Instant::now();
        let first = futures_lite::future::or(
            async { Some(instance.run("loop", &[], Duration::from_secs(60)).await) },
            async {
                sleep(Duration::from_millis(50)).await;
                None
            },
        )
        .await;
        println!(
            "loop with a yield at every tick, dropped at 50 ms: {:?} after {}",
            first.map(|outcome| outcome.text()),
            ms(start.elapsed())
        );
        instance.store.data_mut().yield_on_tick = false;
        println!("  next call on the same instance: {}", instance.run("count", &[], COMMAND).await.text());

        // One thread, two plugins: A loops for 300 ms, B answers meanwhile.
        let mut a = ready(&d1, &files).await;
        let mut b = ready(&d1, &files).await;
        a.store.data_mut().yield_on_tick = true;
        let start = Instant::now();
        let (looped, answers) = futures_lite::future::zip(
            async { a.run("loop", &[], Duration::from_millis(300)).await.text() },
            async {
                let mut times = Vec::new();
                for _ in 0..5 {
                    sleep(Duration::from_millis(20)).await;
                    let begin = Instant::now();
                    let _ = b.run("noop", &[], COMMAND).await;
                    times.push(format!("{} at {}", ms(begin.elapsed()), ms(start.elapsed())));
                }
                times
            },
        )
        .await;
        println!("one thread: A {looped} after {}; B answered meanwhile: {answers:?}", ms(start.elapsed()));
    });
}

/// A big plugin made up for the measure: `modules` files of `functions` functions each, all imported by
/// `main.js`.
pub fn big_plugin(modules: usize, functions: usize) -> Vec<SourceFile> {
    let mut files = Vec::new();
    let mut main = String::from("import { answer } from \"webcyclone\";\n");
    for module in 0..modules {
        let mut text = String::new();
        for function in 0..functions {
            text.push_str(&format!(
                "export function f{function}(value) {{\n  const table = [\"alpha {function}\", \"beta {module}\", \
                 \"gamma\"];\n  let total = 0;\n  for (const item of table) {{ total += item.length * {function}; }}\n  \
                 if (value > {function}) {{ return {{ kind: \"big\", total, label: `#${{value}}` }}; }}\n  \
                 return table.map((item) => item.toUpperCase()).join(\",\") + total;\n}}\n"
            ));
        }
        text.push_str(&format!("export class Store{module} {{ constructor() {{ this.items = new Map(); }} add(k, v) {{ this.items.set(k, v); return this; }} }}\n"));
        files.push(SourceFile { path: format!("lib/part{module}.js"), text });
        main.push_str(&format!("import * as part{module} from \"./lib/part{module}.js\";\n"));
    }
    main.push_str("export async function run(command) { if (command === \"noop\") return \"\"; return String(part0.f1(5)); }\n");
    files.insert(0, SourceFile { path: "main.js".into(), text: main });
    files
}

/// Question 2 and 6: activation of a big plugin, from source and from bytecode.
pub fn big() {
    let module = d1::module_path("sync");
    let d1 = D1::new(options(), TICK, &module);
    for (modules, functions) in [(10usize, 200usize), (10, 1000)] {
        let files = big_plugin(modules, functions);
        let source: usize = files.iter().map(|file| file.text.len()).sum();
        block_on(async {
            let mut instance = d1.instance(256 << 20, default_limits()).await;
            let start = Instant::now();
            let bytecode = match instance.compile(&files, "main.js").await {
                Outcome::Done(bytecode) => bytecode,
                other => panic!("{}", other.text()),
            };
            println!(
                "big plugin: {} files, {} KiB of source; compile to bytecode {}, {} KiB of bytecode",
                files.len(),
                source >> 10,
                ms(start.elapsed()),
                bytecode.len() >> 10
            );
            for from_bytecode in [false, true] {
                let mut total = Samples::default();
                for _ in 0..20 {
                    let start = Instant::now();
                    let mut instance = d1.instance(256 << 20, default_limits()).await;
                    let outcome = if from_bytecode {
                        instance.load_bytecode(&bytecode).await
                    } else {
                        instance.load_source(&files, "main.js").await
                    };
                    assert!(matches!(outcome, Outcome::Done(())), "{}", outcome.text());
                    let answer = instance.run("noop", &[], COMMAND).await;
                    assert!(matches!(answer, Outcome::Done(_)), "{}", answer.text());
                    total.add(start.elapsed());
                }
                println!("  {}", total.line(if from_bytecode { "activation from bytecode" } else { "activation from source" }));
            }
        });
    }
}
