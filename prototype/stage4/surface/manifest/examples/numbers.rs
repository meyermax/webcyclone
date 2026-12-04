//! The costs the host pays around a plugin, in the process, release build:
//!
//!     cargo run --release --example numbers
//!
//! One line a measure: median and worst of the runs. Files go to a temporary directory.

use std::{
    collections::BTreeSet,
    fs,
    hint::black_box,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_core::{Registry, TrustLevel, testing};
use webcyclone_plugin_api::{Plugin, VERSION};
use webcyclone_stage4_surface_probe::{
    activation::{self, Event},
    permissions::{self, FileScope, Grant, Grants, Permission, PluginPlace},
    plugin_toml,
    storage::{Limits, Store},
};

fn line(name: &str, mut times: Vec<Duration>) {
    times.sort();
    let median = times[times.len() / 2];
    let worst = times[times.len() - 1];
    let unit = |d: Duration| {
        let us = d.as_secs_f64() * 1e6;
        if us < 1.0 { format!("{:8.0} ns", us * 1000.0) } else if us < 1000.0 { format!("{us:8.1} µs") } else { format!("{:8.2} ms", us / 1000.0) }
    };
    println!("{name:<58} runs {:>5}  median {}  worst {}", times.len(), unit(median), unit(worst));
}

fn time(runs: usize, mut work: impl FnMut()) -> Vec<Duration> {
    (0..runs)
        .map(|_| {
            let began = Instant::now();
            work();
            began.elapsed()
        })
        .collect()
}

fn main() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins");
    for name in ["hello", "todo", "no-console"] {
        let folder = examples.join(name);
        line(&format!("plugin.toml + strings of `{name}` from the disk"), time(2000, || {
            black_box(plugin_toml::read_folder(&folder).unwrap());
        }));
    }
    let text = fs::read_to_string(examples.join("no-console/plugin.toml")).unwrap();
    line("plugin.toml of `no-console` from memory", time(5000, || {
        black_box(plugin_toml::parse(&text, Vec::new(), "plugin.toml").unwrap());
    }));
    let parsed = plugin_toml::read_folder(&examples.join("no-console")).unwrap();
    line("registry: register `no-console` (manifest checks)", time(2000, || {
        let mut manifest = parsed.manifest.clone();
        manifest.api_version = VERSION.into();
        let handlers = testing::handlers(|_| std::future::ready(Ok(())));
        let registry = Registry::new();
        black_box(registry.register(Plugin { manifest, handlers }, TrustLevel::BuiltIn).unwrap());
    }));
    // Who called a service: the contribution a call names belongs to the caller (backlog 2026-11-25).
    let registry = Registry::new();
    for id in ["acme.p1", "acme.p2", "acme.p3", "acme.p4"] {
        let mut manifest = parsed.manifest.clone();
        manifest.id = id.into();
        manifest.api_version = VERSION.into();
        let text = text.replace("acme.no-console", id);
        let renamed = plugin_toml::parse(&text, parsed.manifest.strings.clone(), "plugin.toml").unwrap();
        manifest.contributions = renamed.manifest.contributions;
        let handlers = testing::handlers(|_| std::future::ready(Ok(())));
        registry.register(Plugin { manifest, handlers }, TrustLevel::BuiltIn).unwrap();
    }
    line("who called: the owner of a contribution in a registry of 4", time(20000, || {
        let found = registry.find::<webcyclone_plugin_api::languages::LanguageProvider>(black_box("acme.p3.checks"));
        black_box(found.is_some_and(|entry| entry.plugin.as_str() == "acme.p3"));
    }));
    let triggers = activation::triggers(&parsed);
    line("activation: does an opened document wake it", time(20000, || {
        black_box(activation::wakes(&triggers, &Event::DocumentOpened { language: black_box("css") }));
    }));

    let dir = tempfile::tempdir().unwrap();
    let real = fs::canonicalize(dir.path()).unwrap();
    let root = real.join("project");
    fs::create_dir_all(root.join("src/deep/er/still")).unwrap();
    fs::write(root.join("src/deep/er/still/a.ts"), "a").unwrap();
    let outside = real.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("s.txt"), "s").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.join("s.txt"), root.join("src/link.txt")).unwrap();
    let allowed = BTreeSet::from([Permission::ReadFiles(FileScope::Project), Permission::WriteFiles(FileScope::Project)]);
    for (name, path, write) in [
        ("a file 4 directories deep", root.join("src/deep/er/still/a.ts"), false),
        ("a new file", root.join("src/deep/er/still/new.ts"), true),
        ("a link that leads out (refused)", root.join("src/link.txt"), false),
    ] {
        line(&format!("permission by real path: {name}"), time(5000, || {
            black_box(permissions::check_file(&path, write, &allowed, &root, &real).is_ok());
        }));
    }
    let requested = plugin_toml::read_folder(&examples.join("todo")).unwrap().permissions;
    let grant = Grant { id: "acme.todo".into(), place: PluginPlace::Global, granted: requested.0.clone(), refused: None };
    line("permissions: fingerprint and decision", time(20000, || {
        black_box(permissions::decide(Some(&grant), &requested));
        black_box(requested.fingerprint());
    }));
    let grants = Grants { file: real.join("data/plugin-permissions.toml") };
    for n in 0..50 {
        let mut grant = grant.clone();
        grant.id = format!("acme.p{n}");
        grants.put(grant).unwrap();
    }
    line("grants: write one of 50 (lock, read, write whole)", time(30, || {
        grants.put(grant.clone()).unwrap();
    }));
    line("grants: read 50", time(200, || {
        black_box(grants.read().unwrap());
    }));

    let limits = Limits::default();
    for (name, size, count) in [("1 KiB", 1024, 1), ("64 KiB", 64 * 1024, 1), ("1 MiB", 1024 * 1024, 1), ("8 MiB (8 × 1 MiB)", 1024 * 1024 - 16, 8)] {
        let file: PathBuf = real.join(format!("data/plugin-data/acme.p/{size}-{count}.json"));
        let mut store = Store::open(file.clone(), None, limits).unwrap();
        let value = "x".repeat(size);
        for n in 0..count {
            store.set(&format!("k{n}"), Some(value.clone())).unwrap();
        }
        line(&format!("data store: write the file whole, {name}"), time(20, || {
            store.set("k0", Some(value.clone())).unwrap();
            assert!(store.save().unwrap());
        }));
        line(&format!("data store: open, {name}"), time(20, || {
            black_box(Store::open(file.clone(), None, limits).unwrap());
        }));
        line(&format!("data store: get from memory, {name}"), time(20000, || {
            black_box(store.get(black_box("k0")));
        }));
    }
}
