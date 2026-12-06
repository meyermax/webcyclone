//! What the repository of the configuration costs in the product (docs/plans/stage-5/report-step-6.md): a change of
//! a method, `changes.commit` of a plugin, the rollback of the last change, the list, through the queue as the
//! application calls them; then a history of 1000 changes.
//!
//!   cargo run -p webcyclone-config-repository --example measure -- <empty directory> [repetitions]

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use futures_lite::future::block_on;
use webcyclone_config_repository::{Actor, Changes, Layout, Repository, Scope, Target, write_file};

fn main() {
    let mut args = std::env::args().skip(1);
    let work = PathBuf::from(
        args.next()
            .expect("usage: measure <empty directory> [repetitions]"),
    );
    let repetitions: usize = args.next().map_or(30, |count| count.parse().unwrap());
    std::fs::create_dir_all(&work).unwrap();
    let work = std::fs::canonicalize(&work).unwrap();
    let (settings, data) = (work.join("settings"), work.join("data"));
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples");
    for id in ["acme.hello", "acme.todo", "acme.no-console"] {
        copy(&examples.join(id), &settings.join("plugins").join(id));
    }
    std::fs::write(
        settings.join("settings.toml"),
        "[editor]\nautosave = false\n",
    )
    .unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let changes = Changes::start(Repository::searching(
        Layout::separate(&settings, &data),
        std::env::var_os("PATH"),
    ));
    let agent = || Actor::Agent("measure".into());
    let started = Instant::now();
    block_on(changes.ensure()).unwrap();
    println!(
        "first commit (init and every file): {:.1} ms",
        ms(started.elapsed())
    );

    let set = |number: usize| {
        let text = format!("[editor]\nautosave = false\nsize = {number}\n");
        block_on(changes.change(
            agent(),
            "settings.set",
            "size",
            vec!["settings.toml".into()],
            move |root| Ok(vec![write_file(root, "settings.toml", text.as_bytes())?]),
        ))
        .unwrap();
    };
    let mut method = Vec::new();
    let mut commit = Vec::new();
    let mut rollback = Vec::new();
    for number in 0..repetitions {
        let started = Instant::now();
        set(number);
        method.push(started.elapsed());
        let readme = settings.join("plugins/acme.hello/README.md");
        let text = std::fs::read_to_string(&readme).unwrap();
        std::fs::write(&readme, format!("{text}\nline {number}\n")).unwrap();
        let started = Instant::now();
        block_on(changes.commit(agent(), "readme", "", Scope::Plugin("acme.hello".into())))
            .unwrap();
        commit.push(started.elapsed());
        let started = Instant::now();
        block_on(changes.rollback(agent(), Target::Last)).unwrap();
        rollback.push(started.elapsed());
    }
    println!("settings.set: {}", stats(&mut method));
    println!("changes.commit of a plugin: {}", stats(&mut commit));
    println!("rollback of the last: {}", stats(&mut rollback));

    for number in 0..1000 {
        set(number + 1000);
    }
    let mut list = Vec::new();
    let mut last = Vec::new();
    for _ in 0..repetitions.min(10) {
        let started = Instant::now();
        block_on(changes.list(50)).unwrap();
        list.push(started.elapsed());
        let started = Instant::now();
        let applied = block_on(changes.rollback(agent(), Target::Last)).unwrap();
        last.push(started.elapsed());
        block_on(changes.rollback(agent(), Target::Changes(vec![applied.commit.unwrap()])))
            .unwrap();
    }
    println!("history of 1000 more: list of 50: {}", stats(&mut list));
    println!(
        "history of 1000 more: rollback of the last: {}",
        stats(&mut last)
    );
    let size: u64 = walk(&data.join("configuration.git"));
    println!("directory of git: {} KiB", size / 1024);
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn stats(times: &mut [Duration]) -> String {
    times.sort();
    format!(
        "median {:.1} ms, max {:.1} ms ({} runs)",
        ms(times[times.len() / 2]),
        ms(*times.last().unwrap()),
        times.len()
    )
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn walk(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| match entry.file_type() {
                    Ok(kind) if kind.is_dir() => walk(&entry.path()),
                    _ => entry.metadata().map(|metadata| metadata.len()).unwrap_or(0),
                })
                .sum()
        })
        .unwrap_or(0)
}
