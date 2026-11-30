//! Questions 3 and 4: how long gix and git take on a big repository, how many threads they use, and how
//! fast a status, a walk and a blame stop when asked.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use gix::bstr::ByteSlice;

use crate::{
    R,
    read::{self, Order, StatusRequest},
};

/// `bench <repo> <operation> [arguments] [--times N]`. Prints a line per run and the median and the worst.
///
/// Operations with gix: `open`, `status`, `status-no-ignored`, `status-collapsed`, `log <n|all> [topo|date|time]`,
/// `log-all-refs`, `log-author <text>`, `blame <path>`, `refs`, `branch`, `changes <rev>`, `head-blob <path>`.
/// `git <arguments…>` runs the system git instead, with `GIT_OPTIONAL_LOCKS=0`.
pub fn run(args: &[String]) -> R<bool> {
    let mut args: Vec<String> = args.to_vec();
    let mut times = 5;
    if let Some(at) = args.iter().position(|a| a == "--times") {
        times = args.get(at + 1).ok_or("--times needs a number")?.parse()?;
        args.drain(at..at + 2);
    }
    let dir = PathBuf::from(args.first().ok_or("bench needs a repository")?);
    let operation = args.get(1).ok_or("bench needs an operation")?.clone();
    let rest: Vec<String> = args[2..].to_vec();
    let mut runs = Vec::new();
    let mut second = Vec::new();
    let mut what = String::new();
    for _ in 0..times {
        let (first, again, count) = once(&dir, &operation, &rest)?;
        println!(
            "{operation}: {first:.1} ms{}; {count}",
            again
                .map(|again| format!(", again in the same process {again:.1} ms"))
                .unwrap_or_default()
        );
        runs.push(first);
        if let Some(again) = again {
            second.push(again);
        }
        what = count;
    }
    println!(
        "{operation} {}: {} ({what})",
        rest.join(" "),
        stats(&mut runs)
    );
    if !second.is_empty() {
        println!("{operation} again: {}", stats(&mut second));
    }
    Ok(true)
}

fn stats(runs: &mut [f64]) -> String {
    runs.sort_by(f64::total_cmp);
    let median = runs[runs.len() / 2];
    let worst = runs[runs.len() - 1];
    format!(
        "median {median:.1} ms, worst {worst:.1} ms, {} runs",
        runs.len()
    )
}

fn ms(began: Instant) -> f64 {
    began.elapsed().as_secs_f64() * 1000.0
}

/// One run: the time, the time of a second call in the same process when it makes sense, what was read.
fn once(dir: &Path, operation: &str, rest: &[String]) -> R<(f64, Option<f64>, String)> {
    if operation == "git" || operation == "run" {
        let (program, rest) = match operation {
            "git" => ("git", rest),
            _ => (
                rest.first().ok_or("run needs a program")?.as_str(),
                &rest[1..],
            ),
        };
        let began = Instant::now();
        let output = Command::new(program)
            .args(rest)
            .current_dir(dir)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .output()?;
        let elapsed = ms(began);
        if !output.status.success() {
            return Err(format!(
                "{program} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        let lines = output.stdout.lines().count();
        return Ok((
            elapsed,
            None,
            format!("{lines} lines, {} bytes", output.stdout.len()),
        ));
    }
    let began = Instant::now();
    let mut repo = gix::open(dir)?;
    let opened = ms(began);
    if operation == "open" {
        return Ok((opened, None, "opened".into()));
    }
    // What the plugin would do for the log: the commits are looked up again for their messages. `--cache <MiB>`
    // sets another size, 0 turns the cache off.
    let cache_mib: usize = std::env::var("PROBE_OBJECT_CACHE_MIB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(32);
    if cache_mib > 0 {
        repo.object_cache_size_if_unset(cache_mib * 1024 * 1024);
    }
    let status = |request: &StatusRequest| -> R<(f64, usize)> {
        let began = Instant::now();
        let lines = read::status(&repo, request)?;
        Ok((ms(began), lines.len()))
    };
    match operation {
        "status" | "status-no-ignored" | "status-collapsed" => {
            let request = StatusRequest {
                ignored: operation == "status",
                untracked: if operation == "status-collapsed" {
                    gix::status::UntrackedFiles::Collapsed
                } else {
                    gix::status::UntrackedFiles::Files
                },
                interrupt: None,
            };
            let (first, count) = status(&request)?;
            let (again, _) = status(&request)?;
            Ok((
                opened + first,
                Some(again),
                format!("{count} entries, open {opened:.1} ms"),
            ))
        }
        "log" => {
            let limit = match rest.first().map(String::as_str) {
                None | Some("all") => usize::MAX,
                Some(n) => n.parse()?,
            };
            let order = match rest.get(1).map(String::as_str) {
                None | Some("topo") => Order::Topo,
                Some("date") => Order::Date,
                Some("time") => Order::Time,
                Some(other) => return Err(format!("no order {other}").into()),
            };
            let head = repo.head_id()?.detach();
            let began = Instant::now();
            let lines = read::log(&repo, &[head], order, limit, None)?;
            Ok((
                ms(began),
                None,
                format!("{} commits, open {opened:.1} ms", lines.len()),
            ))
        }
        "log-all-refs" => {
            let began = Instant::now();
            let tips = read::all_tips(&repo)?;
            let lines = read::log(&repo, &tips, Order::Topo, usize::MAX, None)?;
            Ok((
                ms(began),
                None,
                format!("{} commits from {} tips", lines.len(), tips.len()),
            ))
        }
        "log-author" => {
            let author = rest.first().ok_or("log-author needs a text")?;
            let head = repo.head_id()?.detach();
            let began = Instant::now();
            let lines = read::log(&repo, &[head], Order::Topo, usize::MAX, Some(author))?;
            Ok((
                ms(began),
                None,
                format!("{} commits of {author}", lines.len()),
            ))
        }
        "first-commit" => {
            // How long until the first commit of a log in topological order is there.
            let head = repo.head_id()?.detach();
            let began = Instant::now();
            let lines = read::log(&repo, &[head], Order::Topo, 1, None)?;
            Ok((ms(began), None, format!("{} commit", lines.len())))
        }
        "blame" => {
            let path = rest.first().ok_or("blame needs a path")?;
            let began = Instant::now();
            let lines = read::blame(&repo, path, true)?;
            Ok((ms(began), None, format!("{} lines", lines.len())))
        }
        "refs" => {
            let began = Instant::now();
            let lines = read::refs(&repo)?;
            Ok((ms(began), None, format!("{} refs", lines.len())))
        }
        "branch" => {
            let began = Instant::now();
            let lines = read::branch(&repo)?;
            Ok((ms(began), None, lines.join("; ")))
        }
        "changes" => {
            let spec = rest.first().ok_or("changes needs a revision")?;
            let id = repo.rev_parse_single(spec.as_str())?.detach();
            let began = Instant::now();
            let lines = read::commit_changes(&repo, id)?;
            Ok((ms(began), None, format!("{} files", lines.len())))
        }
        "head-blob" => {
            let path = rest.first().ok_or("head-blob needs a path")?;
            let began = Instant::now();
            let head = read::head_blob(&repo, path)?.unwrap_or_default();
            let index = read::index_blob(&repo, path)?.unwrap_or_default();
            Ok((
                ms(began),
                None,
                format!("{} + {} bytes", head.len(), index.len()),
            ))
        }
        _ => Err(format!("no operation {operation}").into()),
    }
}

/// The number of threads of a process, as `ps -M` shows them.
fn threads_of(pid: u32) -> usize {
    let output = Command::new("ps")
        .args(["-M", "-p", &pid.to_string()])
        .output();
    match output {
        Ok(output) => output.stdout.lines().count().saturating_sub(1),
        Err(_) => 0,
    }
}

/// `cancel <repo> [path for blame]`: a status, a walk and a blame are asked to stop; how long they go on, and
/// how many threads the status takes.
pub fn cancel(args: &[String]) -> R<bool> {
    let dir = PathBuf::from(args.first().ok_or("cancel needs a repository")?);
    let blame_path = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "src/core/long-history.ts".into());
    let me = std::process::id();
    println!("threads before: {}", threads_of(me));

    // The status: the threads it takes while it runs, how fast it stops.
    for delay in [0u64, 5, 20, 50] {
        let flag = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let worker = {
            let (dir, flag, done) = (dir.clone(), flag.clone(), done.clone());
            thread::spawn(move || -> R<(usize, f64)> {
                let repo = gix::open(&dir)?;
                let began = Instant::now();
                let request = StatusRequest {
                    interrupt: Some(flag),
                    ..Default::default()
                };
                let lines = read::status(&repo, &request);
                done.store(true, Ordering::SeqCst);
                Ok((lines.map(|l| l.len()).unwrap_or(0), ms(began)))
            })
        };
        let began = Instant::now();
        let mut most = 0;
        while began.elapsed() < Duration::from_millis(delay) && !done.load(Ordering::SeqCst) {
            most = most.max(threads_of(me));
            thread::sleep(Duration::from_millis(2));
        }
        let asked = Instant::now();
        flag.store(true, Ordering::SeqCst);
        while !done.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_micros(200));
        }
        let stopped = ms(asked);
        let (entries, total) = worker.join().map_err(|_| "status panicked")??;
        println!(
            "status asked to stop after {delay} ms: stopped {stopped:.1} ms later, ran {total:.1} ms, {entries} entries, \
             at most {most} threads in the process"
        );
    }
    // A whole status without a stop, with threads sampled all along.
    {
        let done = Arc::new(AtomicBool::new(false));
        let worker = {
            let (dir, done) = (dir.clone(), done.clone());
            thread::spawn(move || -> R<f64> {
                let repo = gix::open(&dir)?;
                let began = Instant::now();
                read::status(&repo, &StatusRequest::default())?;
                done.store(true, Ordering::SeqCst);
                Ok(ms(began))
            })
        };
        let mut most = 0;
        while !done.load(Ordering::SeqCst) {
            most = most.max(threads_of(me));
            thread::sleep(Duration::from_millis(1));
        }
        let total = worker.join().map_err(|_| "status panicked")??;
        println!(
            "whole status {total:.1} ms, at most {most} threads in the process (main and sampler included)"
        );
    }

    // The walk: an iterator, so it stops between two commits; the first commit of a topological order waits
    // for the walk of everything without a commit-graph.
    {
        let repo = gix::open(&dir)?;
        let head = repo.head_id()?.detach();
        let began = Instant::now();
        let mut walk = repo
            .rev_walk([head])
            .sorting(gix::revision::walk::Sorting::TopoOrder)
            .all()?;
        let first = walk.next();
        let to_first = ms(began);
        let between = Instant::now();
        let mut count = 0;
        for _ in walk.by_ref().take(1000) {
            count += 1;
        }
        let per_commit = ms(between) / count.max(1) as f64;
        drop(walk);
        println!(
            "topological walk: first commit after {to_first:.1} ms ({}), then {per_commit:.4} ms per commit; \
             dropping the iterator stops it",
            if first.is_some() { "found" } else { "none" }
        );
    }

    // The blame: no flag of its own; the objects it reads go through a wrapper that fails once asked.
    for delay in [10u64, 100] {
        let flag = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let worker = {
            let (dir, flag, done, path) =
                (dir.clone(), flag.clone(), done.clone(), blame_path.clone());
            thread::spawn(move || -> R<(String, f64)> {
                let repo = gix::open(&dir)?;
                let began = Instant::now();
                let outcome = interruptible_blame(&repo, &path, flag);
                done.store(true, Ordering::SeqCst);
                let what = match outcome {
                    Ok(lines) => format!("finished, {lines} lines"),
                    Err(error) => format!(
                        "stopped: {}",
                        error.to_string().lines().next().unwrap_or_default()
                    ),
                };
                Ok((what, ms(began)))
            })
        };
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(delay) && !done.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(1));
        }
        let asked = Instant::now();
        flag.store(true, Ordering::SeqCst);
        while !done.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_micros(200));
        }
        let stopped = ms(asked);
        let (what, total) = worker.join().map_err(|_| "blame panicked")??;
        println!(
            "blame asked to stop after {delay} ms: {what} {stopped:.1} ms later, ran {total:.1} ms"
        );
    }
    Ok(true)
}

/// Object access that fails once `stop` is set: the way to stop `gix_blame::file`, which has no flag.
#[derive(Clone)]
struct Stoppable {
    objects: gix::OdbHandle,
    stop: Arc<AtomicBool>,
}

impl Stoppable {
    fn check(&self) -> gix::Result<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(gix::Error::from_error(gix::error::message("interrupted")));
        }
        Ok(())
    }
}

impl gix::objs::Find for Stoppable {
    fn try_find<'a>(
        &self,
        id: &gix::oid,
        buffer: &'a mut Vec<u8>,
    ) -> gix::Result<Option<gix::objs::Data<'a>>> {
        self.check()?;
        self.objects.try_find(id, buffer)
    }
}

impl gix::objs::FindHeader for Stoppable {
    fn try_header(&self, id: &gix::oid) -> gix::Result<Option<gix::objs::Header>> {
        self.check()?;
        self.objects.try_header(id)
    }
}

fn interruptible_blame(repo: &gix::Repository, path: &str, stop: Arc<AtomicBool>) -> R<usize> {
    let head = repo.head_id()?.detach();
    let objects = Stoppable {
        objects: repo.objects.clone(),
        stop,
    };
    let mut resources = repo.diff_resource_cache_for_tree_diff()?;
    let options = gix::blame::Options {
        diff_algorithm: repo.diff_algorithm()?,
        ranges: Default::default(),
        since: None,
        rewrites: Some(Default::default()),
        debug_track_path: false,
    };
    let outcome = gix::blame::file(
        &objects,
        gix::blame::Start::Commit(head),
        repo.commit_graph_if_enabled()?,
        &mut resources,
        path.as_bytes().as_bstr(),
        options,
    )?;
    Ok(outcome
        .entries
        .iter()
        .map(|entry| entry.len.get() as usize)
        .sum())
}
