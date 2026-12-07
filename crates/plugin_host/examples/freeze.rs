//! The numbers of the frozen plugin for the report of step 10 of stage 4 (docs/decisions/0079): run with
//! `cargo run --release -p webcyclone-plugin-host --example freeze -- <scratch directory>`.
//!
//! A plugin of five TypeScript files, each run in a process of the host of its own with the caches of wasmtime
//! warm: the first activation of the draft (read, convert, load), the freeze of the draft that runs (the snapshot,
//! the bytecode, `frozen/`), the first activation of the frozen plugin in another project with the bytecode in
//! the cache and without it (made again from the snapshot). The tests have no thresholds of time; this measures.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use webcyclone_core::{
    Runtime,
    testing::{TestHost, ThreadRuntime, eventually, wait},
};
use webcyclone_plugin_host::{
    Settings,
    lifecycle::{
        GrantAsked, PluginState, ProcessPlugins, ProcessSettings, ProjectParts, ProjectPlugins,
    },
};

const RUNS: usize = 20;

/// A module of about a hundred lines: types, a class, functions.
fn module(name: &str) -> String {
    let mut text = format!(
        "export interface {name}Item {{\n  readonly id: number;\n  label: string;\n  done?: boolean;\n}}\n\n\
         export class {name}List {{\n  private items: {name}Item[] = [];\n\n  \
         add(label: string): {name}Item {{\n    const item: {name}Item = {{ id: this.items.length, label }};\n    \
         this.items.push(item);\n    return item;\n  }}\n\n  \
         get count(): number {{\n    return this.items.length;\n  }}\n}}\n\n"
    );
    for index in 0..12 {
        text.push_str(&format!(
            "export function {name}Step{index}(values: readonly number[], factor: number = {index}): number {{\n  \
             let sum = 0;\n  for (const value of values) {{\n    sum += value * factor;\n  }}\n  \
             return sum as number;\n}}\n\n"
        ));
    }
    text
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, text).expect("the file");
}

/// `<folder>/acme.five`: `src/main.ts` imports four modules.
fn plugin(folder: &Path) {
    let plugin = folder.join("acme.five");
    write(
        &plugin.join("plugin.toml"),
        "id = \"acme.five\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[[command]]\nid = \"acme.five.go\"\ntitle-key = \"go\"\n",
    );
    write(
        &plugin.join("strings/en.toml"),
        "name = \"Five\"\ngo = \"Go\"\n",
    );
    let names = ["Alpha", "Beta", "Gamma", "Delta"];
    for name in names {
        write(
            &plugin.join(format!("src/{}.ts", name.to_lowercase())),
            &module(name),
        );
    }
    let imports: String = names
        .iter()
        .map(|name| {
            format!(
                "import {{ {name}List, {name}Step3 }} from \"./{}\";\n",
                name.to_lowercase()
            )
        })
        .collect();
    let uses: String = names
        .iter()
        .map(|name| format!("      total += {name}Step3([1, 2, 3]) + new {name}List().count;\n"))
        .collect();
    write(
        &plugin.join("src/main.ts"),
        &format!(
            "import {{ toolWindows, type Plugin }} from \"webcyclone:plugin\";\n{imports}\n\
             export default {{\n  commandHandler: {{\n    run(command: string): void {{\n      let total = 0;\n\
             {uses}      toolWindows.refresh(`${{command}} ${{total}}`, undefined);\n    }},\n  }},\n\
             }} satisfies Plugin;\n{}",
            module("Main")
        ),
    );
}

struct Project {
    test: TestHost,
    plugins: ProjectPlugins,
    _root: tempfile::TempDir,
}

fn project(process: &ProcessPlugins) -> Project {
    let root = tempfile::tempdir().expect("a project");
    let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
    let test = TestHost::new(runtime.clone());
    test.trust.set(true);
    let plugins = ProjectPlugins::start(
        process,
        ProjectParts {
            calls: test.calls.clone(),
            services: test.host(),
            runtime,
            root: root.path().to_owned(),
            trust: test.trust.clone(),
            changes: None,
            decision: Arc::new(GrantAsked),
            tell: Arc::new(|errors| eprintln!("told: {errors:?}")),
            withdraw: Arc::new(|_| {}),
        },
    );
    eventually(|| {
        plugins
            .statuses()
            .iter()
            .any(|status| matches!(status.state, PluginState::Registered | PluginState::Running))
    });
    plugins.first_frame();
    Project {
        test,
        plugins,
        _root: root,
    }
}

/// The first command of the plugin: what wakes it.
fn first_command(project: &Project) -> Duration {
    let began = Instant::now();
    let call = project
        .test
        .calls
        .run_command("acme.five.go", Vec::new())
        .expect("the command");
    wait(call).expect("it runs");
    began.elapsed()
}

struct Samples(&'static str, Vec<Duration>);

impl Samples {
    fn line(&mut self) -> String {
        self.1.sort();
        let ms = |duration: Duration| format!("{:.2} ms", duration.as_secs_f64() * 1000.0);
        format!(
            "{}: median {}, worst {}, best {} ({} runs)",
            self.0,
            ms(self.1[self.1.len() / 2]),
            ms(self.1[self.1.len() - 1]),
            ms(self.1[0]),
            self.1.len()
        )
    }
}

fn main() {
    let scratch = PathBuf::from(std::env::args().nth(1).expect("a scratch directory"));
    let cache = scratch.join("cache");
    let mut draft = Samples(
        "first activation of the draft (read, convert, load, the command)",
        Vec::new(),
    );
    let mut freeze = Samples(
        "freeze of the draft that runs (snapshot, bytecode, frozen/)",
        Vec::new(),
    );
    let mut cached = Samples(
        "first activation of the frozen plugin, bytecode in the cache",
        Vec::new(),
    );
    let mut rebuilt = Samples(
        "first activation of the frozen plugin, bytecode made again",
        Vec::new(),
    );
    for run in 0..RUNS {
        let config = scratch.join(format!("run-{run}"));
        let _ = std::fs::remove_dir_all(&config);
        plugin(&config.join("plugins"));
        let process = ProcessPlugins::new(ProcessSettings {
            global: Some(config.join("plugins")),
            cache: Some(cache.clone()),
            safe_mode: false,
            watch_the_disk: false,
            host: Settings::default(),
            data: Some(config.join("data")),
        });
        wait(process.prepare()).expect("the engine and the converter");

        let first = project(&process);
        draft.1.push(first_command(&first));
        let began = Instant::now();
        wait(first.plugins.freeze("acme.five")).expect("frozen");
        freeze.1.push(began.elapsed());

        let second = project(&process);
        cached.1.push(first_command(&second));
        std::fs::remove_dir_all(cache.join("bytecode/acme.five")).expect("the bytecode was kept");
        let third = project(&process);
        rebuilt.1.push(first_command(&third));
        for project in [first, second, third] {
            project.plugins.close();
        }
        let _ = std::fs::remove_dir_all(&config);
    }
    for samples in [&mut draft, &mut freeze, &mut cached, &mut rebuilt] {
        println!("{}", samples.line());
    }
}
