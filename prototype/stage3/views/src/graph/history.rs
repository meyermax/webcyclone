//! A synthetic history of a repository: commits with branches and merges, without git (GIT-6).
//!
//! The generator simulates work forward in time: commits on the main branch and on feature branches,
//! branches that start from the main one or from another branch, merges, release tags, branches that are
//! left and never merged. The result is in the order of `git log`: the newest first, every commit before
//! its parents. Everything comes from one seed, so a number in the report is reproduced by the same seed.

use std::ops::Range;

/// The commits from the newest to the oldest. A commit is named by its place in this order; its parents
/// are later in it.
pub struct History {
    pub commits: Vec<Commit>,
    /// The parents of all commits, each commit has a range of them.
    pub parents: Vec<u32>,
    pub authors: Vec<String>,
    pub refs: Vec<Ref>,
    /// The words of the messages; a message is a few of them.
    words: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug)]
pub struct Commit {
    parents: (u32, u32),
    pub author: u16,
    /// Seconds since 1970.
    pub time: i64,
    /// What the message is made of, see [`History::message`].
    message: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    pub name: String,
    pub kind: RefKind,
    pub commit: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefKind {
    Head,
    Local,
    Remote,
    Tag,
}

impl History {
    pub fn len(&self) -> usize {
        self.commits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commits.is_empty()
    }

    pub fn parents(&self, commit: usize) -> &[u32] {
        let (start, end) = self.commits[commit].parents;
        &self.parents[start as usize..end as usize]
    }

    /// The subject of the message, made when it is asked for: only the visible rows ask.
    pub fn message(&self, commit: usize) -> String {
        let mut seed = self.commits[commit].message;
        let mut next = || {
            seed = splitmix(seed);
            seed
        };
        let verbs = [
            "Fix", "Add", "Remove", "Refactor", "Update", "Speed up", "Document", "Test",
        ];
        let verb = verbs[(next() % verbs.len() as u64) as usize];
        let count = 2 + next() % 5;
        let mut message = String::from(verb);
        for _ in 0..count {
            message.push(' ');
            message.push_str(self.words[(next() % self.words.len() as u64) as usize]);
        }
        if next() % 3 == 0 {
            message.push_str(&format!(" (#{})", 1000 + next() % 9000));
        }
        message
    }

    /// The short hash shown in the list: made of the place, it only has to look like one.
    pub fn hash(&self, commit: usize) -> String {
        format!("{:07x}", splitmix(commit as u64 ^ 0x9e37) & 0x0fff_ffff)
    }

    /// The refs that point at each commit, by commit.
    pub fn refs_by_commit(&self) -> Vec<Range<u32>> {
        let mut ranges = vec![0..0; self.len()];
        // `refs` is sorted by commit.
        let mut start = 0;
        while start < self.refs.len() {
            let commit = self.refs[start].commit;
            let mut end = start;
            while end < self.refs.len() && self.refs[end].commit == commit {
                end += 1;
            }
            ranges[commit as usize] = start as u32..end as u32;
            start = end;
        }
        ranges
    }

    /// How many bytes the history takes, without the strings of the authors and the refs.
    pub fn bytes(&self) -> usize {
        self.commits.capacity() * size_of::<Commit>() + self.parents.capacity() * size_of::<u32>()
    }

    /// The files a commit changed, made of its place: the changes panel shows them.
    pub fn changes(&self, commit: usize) -> Vec<(char, String)> {
        let mut seed = splitmix(commit as u64 ^ 0xc0ffee);
        let mut next = || {
            seed = splitmix(seed);
            seed
        };
        let count = 1 + next() % 12;
        let dirs = [
            "src",
            "src/views",
            "src/model",
            "tests",
            "docs",
            "packages/app/src",
        ];
        (0..count)
            .map(|_| {
                let status = ['M', 'M', 'M', 'A', 'D', 'R'][(next() % 6) as usize];
                let dir = dirs[(next() % dirs.len() as u64) as usize];
                let word = self.words[(next() % self.words.len() as u64) as usize];
                (status, format!("{dir}/{word}.ts"))
            })
            .collect()
    }
}

/// What the history looks like.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub commits: usize,
    /// How many feature branches may be open at the same time.
    pub open_branches: usize,
    pub seed: u64,
}

impl Shape {
    /// The repository of the acceptance criterion: 50 thousand commits with branches and merges.
    pub fn criterion() -> Self {
        Self {
            commits: 50_000,
            open_branches: 24,
            seed: 3,
        }
    }
}

struct Branch {
    name: String,
    /// The last commit, by the order of generation; `None` before the first one.
    head: Option<u32>,
    /// Where it started, for a branch without commits yet.
    base: u32,
    /// The branch it is merged into.
    target: usize,
    open: bool,
    owner: u16,
    /// Pushed: it has a remote ref.
    pushed: bool,
}

/// Generates a history. Commits are made oldest first; the result is reversed.
pub fn generate(shape: Shape) -> History {
    let mut random = Random(shape.seed);
    let authors: Vec<String> = (0..40)
        .map(|index| {
            let first = [
                "Anna", "Boris", "Chen", "Dana", "Emil", "Fatima", "Goran", "Hana", "Ivan", "Jun",
            ];
            let last = ["Ivanova", "Smith", "Kowalski", "Tanaka"];
            format!("{} {}", first[index % 10], last[index / 10])
        })
        .collect();
    // Zipf-like: few people make most commits.
    let author = |random: &mut Random| -> u16 {
        let value = random.unit();
        ((value * value * value) * 40.0) as u16
    };

    let mut commits: Vec<(Vec<u32>, u16)> = Vec::with_capacity(shape.commits);
    let mut branches = vec![Branch {
        name: "main".into(),
        head: None,
        base: 0,
        target: 0,
        open: true,
        owner: 0,
        pushed: true,
    }];
    let mut release = 0;
    let mut tags: Vec<(String, u32)> = Vec::new();
    let mut feature = 0;

    while commits.len() < shape.commits {
        let open: Vec<usize> = (1..branches.len()).filter(|&b| branches[b].open).collect();
        let roll = random.unit();
        let here = commits.len() as u32;
        if commits.is_empty() {
            commits.push((Vec::new(), 0));
            branches[0].head = Some(here);
            continue;
        }
        if roll < 0.04 && open.len() < shape.open_branches {
            // A new branch: mostly from the main one, sometimes from another open branch or a release.
            feature += 1;
            let from = if random.unit() < 0.8 || open.is_empty() {
                0
            } else {
                open[random.below(open.len())]
            };
            let base = branches[from].head.unwrap_or(branches[from].base);
            let long = random.unit() < 0.05;
            let name = if long {
                release += 1;
                format!("release/{}.{}", release / 10 + 1, release % 10)
            } else {
                let kinds = ["feature", "fix", "chore", "spike"];
                format!("{}/{}-{feature}", kinds[random.below(4)], feature)
            };
            branches.push(Branch {
                name,
                head: None,
                base,
                target: from,
                open: true,
                owner: author(&mut random),
                pushed: random.unit() < 0.7,
            });
            continue;
        }
        let ready: Vec<usize> = open
            .iter()
            .copied()
            .filter(|&b| branches[b].head.is_some())
            .collect();
        if roll < 0.075 && !ready.is_empty() {
            // A merge of a branch into its target.
            let merged = ready[random.below(ready.len())];
            let target = branches[merged].target;
            let target = if branches[target].open { target } else { 0 };
            let into = branches[target].head.unwrap_or(branches[target].base);
            let from = branches[merged].head.expect("ready");
            commits.push((vec![into, from], branches[target].owner));
            branches[target].head = Some(here);
            // Most merged branches are deleted; some go on and are merged again later.
            if random.unit() < 0.85 {
                branches[merged].open = false;
            }
            continue;
        }
        if roll < 0.08 && !open.is_empty() {
            // A branch that nobody merges: it stays as it is.
            let left = open[random.below(open.len())];
            branches[left].open = false;
            continue;
        }
        // An ordinary commit: a third of them on the main branch.
        let on = if open.is_empty() || random.unit() < 0.33 {
            0
        } else {
            open[random.below(open.len())]
        };
        let parent = branches[on].head.unwrap_or(branches[on].base);
        let who = if random.unit() < 0.7 {
            branches[on].owner
        } else {
            author(&mut random)
        };
        commits.push((vec![parent], who));
        branches[on].head = Some(here);
        if on == 0 && random.unit() < 0.002 {
            tags.push((
                format!("v{}.{}.0", tags.len() / 10 + 1, tags.len() % 10),
                here,
            ));
        }
    }

    // Newest first: the place of a commit made as `i` is `n - 1 - i`.
    let n = commits.len() as u32;
    let place = |made: u32| n - 1 - made;
    let mut time = 1_600_000_000_i64;
    let mut times = Vec::with_capacity(commits.len());
    for _ in 0..commits.len() {
        time += 60 + random.below(4 * 3600) as i64;
        times.push(time);
    }
    let mut parents = Vec::with_capacity(commits.len() + commits.len() / 10);
    let mut result = Vec::with_capacity(commits.len());
    for (made, (own, who)) in commits.iter().enumerate().rev() {
        let start = parents.len() as u32;
        parents.extend(own.iter().map(|&parent| place(parent)));
        result.push(Commit {
            parents: (start, parents.len() as u32),
            author: *who,
            time: times[made],
            message: splitmix(shape.seed ^ (made as u64).wrapping_mul(0x5851_f42d)),
        });
    }

    let mut refs = Vec::new();
    for branch in &branches {
        let Some(head) = branch.head else { continue };
        let commit = place(head);
        if branch.name == "main" {
            refs.push(Ref {
                name: "HEAD".into(),
                kind: RefKind::Head,
                commit,
            });
        }
        // Closed branches are deleted locally; some stay on the remote.
        if branch.open {
            refs.push(Ref {
                name: branch.name.clone(),
                kind: RefKind::Local,
                commit,
            });
        }
        if branch.pushed && (branch.open || random.unit() < 0.1) {
            refs.push(Ref {
                name: format!("origin/{}", branch.name),
                kind: RefKind::Remote,
                commit,
            });
        }
    }
    for (name, made) in tags {
        refs.push(Ref {
            name,
            kind: RefKind::Tag,
            commit: place(made),
        });
    }
    refs.sort_by(|a, b| (a.commit, a.kind, &a.name).cmp(&(b.commit, b.kind, &b.name)));

    History {
        commits: result,
        parents,
        authors,
        refs,
        words: WORDS.to_vec(),
    }
}

const WORDS: [&str; 32] = [
    "parser", "tree", "cache", "router", "button", "dialog", "store", "worker", "query", "index",
    "layout", "theme", "editor", "token", "schema", "client", "server", "build", "config",
    "logger", "session", "upload", "search", "graph", "table", "form", "auth", "billing",
    "invoice", "report", "socket", "timer",
];

/// splitmix64: enough randomness for a shape, the same everywhere.
pub fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = splitmix(self.0);
        self.0
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git6_parents_come_after_their_children_and_merges_are_there() {
        let history = generate(Shape {
            commits: 5_000,
            open_branches: 24,
            seed: 3,
        });
        assert_eq!(history.len(), 5_000);
        let mut merges = 0;
        for commit in 0..history.len() {
            let parents = history.parents(commit);
            assert!(parents.iter().all(|&p| p as usize > commit), "{commit}");
            merges += usize::from(parents.len() == 2);
        }
        assert!(merges > 100, "{merges} merges");
        assert!(history.refs.iter().any(|r| r.kind == RefKind::Head));
        let roots = (0..history.len())
            .filter(|&c| history.parents(c).is_empty())
            .count();
        assert_eq!(roots, 1);
    }
}
