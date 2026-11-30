//! Question 6: which files inside the git directory change while a git command runs. The list for the point
//! of the contract «events of `.git`».
//!
//! `watch <dir>[:<dir>…] <label> -- <command…>`: watches the directories (recursively, the same watcher as the
//! core: `notify` with FSEvents), runs the command in the current directory, waits for the late events and prints the
//! paths that changed, relative to the directory they are in. Objects are folded into `objects/…`.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use notify::{EventKind, RecursiveMode, Watcher};

use crate::R;

pub fn run(args: &[String]) -> R<bool> {
    let split = args
        .iter()
        .position(|a| a == "--")
        .ok_or("watch needs -- before the command")?;
    let dirs: Vec<PathBuf> = args
        .first()
        .ok_or("watch needs a directory")?
        .split(':')
        .map(PathBuf::from)
        .collect();
    let label = args.get(1).cloned().unwrap_or_default();
    let command = &args[split + 1..];
    let dirs: Vec<PathBuf> = dirs
        .iter()
        .map(|d| d.canonicalize())
        .collect::<Result<_, _>>()?;

    let seen: Arc<Mutex<BTreeMap<String, Vec<String>>>> = Arc::default();
    let recording = Arc::new(Mutex::new(false));
    let mut watcher = {
        let (seen, recording, dirs) = (seen.clone(), recording.clone(), dirs.clone());
        notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            if !*recording.lock().unwrap() {
                return;
            }
            let kind = match event.kind {
                EventKind::Create(_) => "create",
                EventKind::Remove(_) => "remove",
                EventKind::Modify(notify::event::ModifyKind::Name(_)) => "rename",
                EventKind::Modify(notify::event::ModifyKind::Metadata(_)) => "metadata",
                EventKind::Modify(_) => "modify",
                EventKind::Access(_) => return,
                _ => "other",
            };
            for path in event.paths {
                let Some(name) = name_in(&dirs, &path) else {
                    continue;
                };
                let mut seen = seen.lock().unwrap();
                let kinds = seen.entry(name).or_default();
                if !kinds.iter().any(|k| k == kind) {
                    kinds.push(kind.to_owned());
                }
            }
        })?
    };
    for dir in &dirs {
        watcher.watch(dir, RecursiveMode::Recursive)?;
    }
    // FSEvents tells late: what happened before the start is let pass.
    thread::sleep(Duration::from_millis(500));
    *recording.lock().unwrap() = true;
    // In the current directory: the script goes where the command must run.
    let output = Command::new(&command[0]).args(&command[1..]).output()?;
    thread::sleep(Duration::from_millis(1500));
    *recording.lock().unwrap() = false;
    drop(watcher);

    let seen = seen.lock().unwrap();
    let inside: Vec<String> = seen
        .iter()
        .filter(|(name, _)| name.contains(".git"))
        .map(|(name, kinds)| format!("{name} ({})", kinds.join(",")))
        .collect();
    let outside = seen.keys().filter(|name| !name.contains(".git")).count();
    println!(
        "## {label}: `{}` → code {}; {} paths inside the git directories, {outside} outside",
        command.join(" "),
        output
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or("signal".into()),
        inside.len()
    );
    for line in inside {
        println!("- {line}");
    }
    Ok(output.status.success())
}

/// The path relative to the directory it is in, with the objects folded.
fn name_in(dirs: &[PathBuf], path: &Path) -> Option<String> {
    for (i, dir) in dirs.iter().enumerate() {
        if let Ok(rest) = path.strip_prefix(dir) {
            let rest = rest.to_string_lossy().to_string();
            let prefix = if dirs.len() > 1 {
                format!("[{i}] ")
            } else {
                String::new()
            };
            return Some(prefix + &fold(&rest));
        }
    }
    None
}

fn fold(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    if let Some(at) = parts.iter().position(|p| *p == "objects") {
        let next = parts.get(at + 1).copied().unwrap_or_default();
        let folded = if next.len() == 2 && next.bytes().all(|b| b.is_ascii_hexdigit()) {
            "objects/<xx>/<object>".to_owned()
        } else if next == "pack" {
            let name = parts.get(at + 2).copied().unwrap_or_default();
            let ext = name.rsplit('.').next().unwrap_or_default();
            if name.starts_with("tmp_") {
                format!(
                    "objects/pack/tmp_*{}",
                    if name.contains('.') {
                        format!(".{ext}")
                    } else {
                        String::new()
                    }
                )
            } else {
                format!("objects/pack/pack-*.{ext}")
            }
        } else {
            parts[at..].join("/")
        };
        return parts[..at]
            .iter()
            .map(|p| format!("{p}/"))
            .collect::<String>()
            + &folded;
    }
    path.to_owned()
}
