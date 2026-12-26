//! A session that begins in another project of this process (L38, LG-140, docs/decisions/0212): the person asks for Claude Code
//! in a new working tree, git makes the tree, it opens as a project, and the plugin of that project begins there, as soon as
//! the person trusts the directory. The plugins of two projects have nothing in common but the process.

use std::{
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// A directory that did not open, or was not trusted, for so long is not waited for: the person wants something else by now.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

/// The directories where a session is wanted, without symbolic links, and since when.
static WANTED: Wanted = Wanted(Mutex::new(Vec::new()));

struct Wanted(Mutex<Vec<(String, Instant)>>);

impl Wanted {
    fn change<T>(&self, now: Instant, change: impl FnOnce(&mut Vec<(String, Instant)>) -> T) -> T {
        let mut wanted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        wanted.retain(|(_, since)| now.saturating_duration_since(*since) < PATIENCE);
        change(&mut wanted)
    }

    fn want(&self, directory: &str, now: Instant) {
        self.change(now, |wanted| {
            wanted.retain(|(known, _)| known != directory);
            wanted.push((directory.to_owned(), now));
        });
    }

    fn is_wanted(&self, root: &str, now: Instant) -> bool {
        self.change(now, |wanted| wanted.iter().any(|(known, _)| known == root))
    }

    fn take(&self, root: &str, now: Instant) -> bool {
        self.change(now, |wanted| {
            let before = wanted.len();
            wanted.retain(|(known, _)| known != root);
            wanted.len() < before
        })
    }
}

/// The project that opens in this directory begins with a session.
pub fn want(directory: &str) {
    WANTED.want(directory, Instant::now());
}

/// Whether the project in `root` is to begin with one.
pub fn is_wanted(root: &str) -> bool {
    WANTED.is_wanted(root, Instant::now())
}

/// The same, once.
pub fn take(root: &str) -> bool {
    WANTED.take(root, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l38_lg140_a_session_is_wanted_once_and_not_for_ever() {
        let wanted = Wanted(Mutex::new(Vec::new()));
        let now = Instant::now();
        wanted.want("/shop.worktrees/card", now);
        wanted.want("/shop.worktrees/sum", now);
        assert!(!wanted.is_wanted("/shop", now));
        assert!(wanted.is_wanted("/shop.worktrees/card", now));
        assert!(wanted.take("/shop.worktrees/card", now));
        assert!(!wanted.take("/shop.worktrees/card", now), "once");
        assert!(wanted.is_wanted("/shop.worktrees/sum", now + PATIENCE / 2));
        // Asked for again, it is waited for from then on.
        wanted.want("/shop.worktrees/sum", now + PATIENCE / 2);
        assert!(wanted.is_wanted("/shop.worktrees/sum", now + PATIENCE));
        assert!(!wanted.take("/shop.worktrees/sum", now + PATIENCE * 2));
    }
}
