//! Question 6: what a commit and a rollback cost on this machine, under its programs of protection.
//!
//!   cargo run --release --example measure -- <work directory> [runs]
//!
//! The work directory gets one directory of settings per case; nothing outside of it is written.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use webcyclone_stage5_config_repo::{
    Actor, Git, Layout, Repository, Scope, Target, git::developer_git, repository::write_file,
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let work = PathBuf::from(
        args.first()
            .expect("usage: measure <work directory> [runs]"),
    );
    let runs: usize = args.get(1).map_or(30, |runs| runs.parse().expect("runs"));
    fs::create_dir_all(&work).unwrap();
    let work = fs::canonicalize(&work).unwrap();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../plugins/examples");

    println!("## Start of git --version, {runs} runs\n");
    println!("| git | median | max |\n| --- | --: | --: |");
    let mut programs = vec![PathBuf::from("/opt/homebrew/bin/git")];
    programs.extend(developer_git(&webcyclone_stage5_config_repo::git::RealDisk));
    programs.push(PathBuf::from("/usr/bin/git"));
    for program in &programs {
        if !program.exists() {
            continue;
        }
        let times = (0..runs)
            .map(|_| {
                let started = Instant::now();
                let status = Command::new(program)
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin")
                    .arg("--version")
                    .output()
                    .unwrap();
                assert!(status.status.success());
                started.elapsed()
            })
            .collect();
        println!("| {} | {} |", program.display(), stats(times));
    }

    let homebrew = Git::at(Path::new("/opt/homebrew/bin/git")).ok();
    let developer = developer_git(&webcyclone_stage5_config_repo::git::RealDisk)
        .and_then(|git| Git::at(&git).ok());
    let found = Git::find(None, std::env::var_os("PATH").as_deref()).expect("git");
    println!(
        "\nThe git found: {} {}\n",
        found.program.display(),
        found.version
    );

    println!("## Operations, {runs} runs each\n");
    println!("| case | operation | processes | median | max |\n| --- | --- | --: | --: | --: |");
    for (case, plugins) in [("3 examples of the SDK", 3usize), ("50 plugins", 50)] {
        for (layout_name, inside) in [("data dir", false), ("inside", true)] {
            for (git_name, git) in [("homebrew", &homebrew), ("developer tools", &developer)] {
                let Some(git) = git.clone() else { continue };
                // The full matrix only for the first case; the rest is the separate layout with Homebrew.
                if (inside || git_name != "homebrew") && plugins != 3 {
                    continue;
                }
                let dir = work
                    .join(format!("{}-{plugins}-{layout_name}-{git_name}", runs).replace(' ', "-"));
                let _ = fs::remove_dir_all(&dir);
                let settings = dir.join("settings");
                let data = dir.join("data");
                fs::create_dir_all(&settings).unwrap();
                fs::create_dir_all(&data).unwrap();
                fill(&settings, &examples, plugins);
                let layout = if inside {
                    Layout::inside(&settings)
                } else {
                    Layout::separate(&settings, &data)
                };
                let label = format!("{case}, {layout_name}, {git_name}");
                let repo = Repository::new(git, layout);
                let agent = Actor::Agent("measure".into());
                let (time, processes) = measure(&repo, || repo.ensure().unwrap());
                println!(
                    "| {label} | first commit (git init + all files) | {processes} | {} | — |",
                    millis(time)
                );

                let mut set = Vec::new();
                let mut rollback = Vec::new();
                let mut commit = Vec::new();
                let mut with_found = Vec::new();
                let mut counts = [0u64; 4];
                for run in 0..runs {
                    let (time, n) = measure(&repo, || {
                        set_key(&repo, &agent, &format!("key{run}"), "1");
                    });
                    set.push(time);
                    counts[0] = n;
                    let (time, n) = measure(&repo, || {
                        repo.rollback(&agent, &Target::Last).unwrap();
                    });
                    rollback.push(time);
                    counts[1] = n;
                    let main = settings.join("plugins/acme.p00/src/main.ts");
                    let mut text = fs::read_to_string(&main).unwrap();
                    text.push_str(&format!("// edit {run}\n"));
                    fs::write(&main, text).unwrap();
                    let (time, n) = measure(&repo, || {
                        repo.commit_agent(
                            &agent,
                            "Edit",
                            "",
                            &Scope::Plugin("acme.p00".into()),
                            &[],
                        )
                        .unwrap();
                    });
                    commit.push(time);
                    counts[2] = n;
                    fs::write(settings.join("keymap.toml"), format!("k{run} = 1\n")).unwrap();
                    let (time, n) = measure(&repo, || {
                        set_key(&repo, &agent, &format!("other{run}"), "1");
                    });
                    with_found.push(time);
                    counts[3] = n;
                }
                println!(
                    "| {label} | settings.set | {} | {} |",
                    counts[0],
                    stats(set)
                );
                println!(
                    "| {label} | rollback of the last | {} | {} |",
                    counts[1],
                    stats(rollback)
                );
                println!(
                    "| {label} | changes.commit of a plugin | {} | {} |",
                    counts[2],
                    stats(commit)
                );
                println!(
                    "| {label} | settings.set after an edit of a person | {} | {} |",
                    counts[3],
                    stats(with_found)
                );
                let (time, processes) = measure(&repo, || {
                    repo.changes(50).unwrap();
                });
                println!(
                    "| {label} | changes.list, 50 of {} | {processes} | {} | — |",
                    1 + runs * 5,
                    millis(time)
                );
                println!(
                    "| {label} | size of the directory of git | — | {} KiB | — |",
                    size(&repo.layout().git_dir) / 1024
                );
            }
        }
    }

    // A long history: what reading all of it costs.
    let dir = work.join("history");
    let _ = fs::remove_dir_all(&dir);
    let settings = dir.join("settings");
    fs::create_dir_all(&settings).unwrap();
    fill(&settings, &examples, 3);
    let repo = Repository::new(
        found.clone(),
        Layout::separate(&settings, &dir.join("data")),
    );
    let agent = Actor::Agent("measure".into());
    let started = Instant::now();
    for number in 0..1000 {
        set_key(
            &repo,
            &agent,
            &format!("key{}", number % 50),
            &number.to_string(),
        );
    }
    let thousand = started.elapsed();
    let (list, _) = measure(&repo, || {
        repo.changes(50).unwrap();
    });
    let (last, _) = measure(&repo, || {
        repo.rollback(&agent, &Target::Last).unwrap();
    });
    println!(
        "\n## 1000 changes\n\n1000 settings.set: {} in all ({} each); changes.list of 50: {}; rollback of the last: {}; \
         directory of git: {} KiB\n",
        millis(thousand),
        millis(thousand / 1000),
        millis(list),
        millis(last),
        size(&repo.layout().git_dir) / 1024
    );

    // A binary module, ten versions.
    let dir = work.join("binary");
    let _ = fs::remove_dir_all(&dir);
    let settings = dir.join("settings");
    fs::create_dir_all(&settings).unwrap();
    let repo = Repository::new(found, Layout::separate(&settings, &dir.join("data")));
    repo.ensure().unwrap();
    let before = size(&repo.layout().git_dir);
    let mut times = Vec::new();
    for version in 0..10u32 {
        let module: Vec<u8> = (0..2_000_000u32)
            .map(|n| (n.wrapping_mul(2_654_435_761).wrapping_add(version * 7919) >> 13) as u8)
            .collect();
        let started = Instant::now();
        repo.change(
            &agent,
            "grammar.build",
            "module",
            &["plugins/acme.lines/grammar.wasm"],
            |root| {
                Ok(vec![write_file(
                    root,
                    "plugins/acme.lines/grammar.wasm",
                    &module,
                )?])
            },
        )
        .unwrap();
        times.push(started.elapsed());
    }
    println!(
        "## A module of 2 MB, 10 versions\n\ncommit: {}; directory of git grew by {} KiB\n",
        stats(times),
        (size(&repo.layout().git_dir) - before) / 1024
    );
}

fn set_key(repo: &Repository, agent: &Actor, key: &str, value: &str) {
    repo.change(
        agent,
        "settings.set",
        &format!("settings.set: {key} = {value}"),
        &["settings.toml"],
        |root| {
            let old = fs::read_to_string(root.join("settings.toml")).unwrap_or_default();
            let mut lines: Vec<String> = old
                .lines()
                .filter(|line| line.split('=').next().map(str::trim) != Some(key))
                .map(str::to_owned)
                .collect();
            lines.push(format!("{key} = {value}"));
            Ok(vec![write_file(
                root,
                "settings.toml",
                (lines.join("\n") + "\n").as_bytes(),
            )?])
        },
    )
    .unwrap();
}

/// The time of `operation` and the processes of git it started.
fn measure(repo: &Repository, operation: impl FnOnce()) -> (Duration, u64) {
    let before = repo.git().runs();
    let started = Instant::now();
    operation();
    (started.elapsed(), repo.git().runs() - before)
}

/// `plugins` folders copied from the examples, `acme.p00`…, and the settings and key bindings.
fn fill(settings: &Path, examples: &Path, plugins: usize) {
    let sources = ["acme.hello", "acme.todo", "acme.no-console"];
    for number in 0..plugins {
        let from = examples.join(sources[number % 3]);
        let to = settings.join(format!("plugins/acme.p{number:02}"));
        copy(&from, &to);
    }
    fs::write(settings.join("settings.toml"), "ui.theme = \"dark\"\n").unwrap();
    fs::write(settings.join("keymap.toml"), "").unwrap();
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| {
                    let kind = entry.file_type().unwrap();
                    if kind.is_dir() {
                        size(&entry.path())
                    } else {
                        entry.metadata().map_or(0, |m| m.len())
                    }
                })
                .sum()
        })
        .unwrap_or(0)
}

fn stats(mut times: Vec<Duration>) -> String {
    times.sort();
    let median = times[times.len() / 2];
    let max = *times.last().unwrap();
    format!("{} | {}", millis(median), millis(max))
}

fn millis(time: Duration) -> String {
    format!("{:.1} ms", time.as_secs_f64() * 1000.0)
}
