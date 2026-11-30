//! The numbers of the layout of the log graph without a window (GIT-6):
//!
//!     cargo run --release --example graph_numbers
//!
//! For each history: how long generating it takes (not a part of the product: git gives the commits),
//! the layout at once and by parts of 1000 commits (the longest part), the bytes of the history and of the
//! graph, the widest row, the branch filter and the author filter. Each number is the median of 5 runs.

use std::time::{Duration, Instant};

use webcyclone_stage3_views_probe::graph::{
    self,
    history::{Shape, generate},
};

fn main() {
    let shapes = [
        Shape::criterion(),
        Shape {
            commits: 50_000,
            open_branches: 120,
            seed: 3,
        },
        Shape {
            commits: 500_000,
            open_branches: 24,
            seed: 3,
        },
    ];
    for shape in shapes {
        measure(shape);
    }
    commit_tree(20_000);
}

/// The tree of the Commit window (GIT-2): made of the changes, all checked and cleared, the paths to commit.
fn commit_tree(count: usize) {
    use webcyclone_stage3_views_probe::git::changes::{ChangeTree, sample};
    let changes = sample(count);
    let mut made = Vec::new();
    let mut toggled = Vec::new();
    let mut paths = Vec::new();
    for _ in 0..5 {
        let began = Instant::now();
        let mut tree = ChangeTree::new(&changes);
        made.push(began.elapsed());
        let began = Instant::now();
        tree.toggle(0);
        toggled.push(began.elapsed());
        let began = Instant::now();
        let checked = tree.checked_paths();
        paths.push(began.elapsed());
        assert!(!checked.is_empty() || tree.checked_count() == 0);
    }
    println!("== commit tree of {count} changed files");
    println!(
        "made {}, root checked or cleared {}, paths of the checked {}",
        ms(median(made)),
        ms(median(toggled)),
        ms(median(paths))
    );
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

fn ms(duration: Duration) -> String {
    format!("{:.2} ms", duration.as_secs_f64() * 1000.0)
}

fn measure(shape: Shape) {
    println!(
        "== {} commits, up to {} open branches, seed {}",
        shape.commits, shape.open_branches, shape.seed
    );
    let began = Instant::now();
    let history = generate(shape);
    println!("generate            {}", ms(began.elapsed()));
    let merges = (0..history.len())
        .filter(|&c| history.parents(c).len() > 1)
        .count();
    println!(
        "merges              {merges}; refs {}; history bytes {}",
        history.refs.len(),
        history.bytes()
    );

    let mut whole = Vec::new();
    let mut longest_part = Vec::new();
    let mut shown = None;
    for _ in 0..5 {
        let began = Instant::now();
        let mut longest = Duration::ZERO;
        let mut part = Instant::now();
        let result = graph::lay_out_all(&history, 1000, |_| {
            longest = longest.max(part.elapsed());
            part = Instant::now();
        });
        whole.push(began.elapsed());
        longest_part.push(longest);
        shown = Some(result);
    }
    let shown = shown.expect("five runs");
    let graph = shown.graph.as_ref().expect("graph");
    let edges_per_row = graph.edges.len() as f64 / graph.rows.len() as f64;
    println!(
        "layout              {} (median of 5), longest part of 1000 commits {}",
        ms(median(whole)),
        ms(median(longest_part))
    );
    println!(
        "graph               width {} columns, {:.1} edges per row, {} bytes ({:.1} MiB)",
        graph.width,
        edges_per_row,
        graph.bytes(),
        graph.bytes() as f64 / 1024.0 / 1024.0
    );
    let widest = (0..graph.rows.len())
        .map(|row| graph.edges(row).len())
        .max()
        .unwrap_or(0);
    println!("widest row          {widest} edges");

    let mut whole = Vec::new();
    let mut compact = None;
    for _ in 0..5 {
        let began = Instant::now();
        compact = Some(graph::lay_out_compact(&history, 1000, |_| {}));
        whole.push(began.elapsed());
    }
    let compact = compact.expect("five runs");
    let compact = compact.graph.as_ref().expect("graph");
    println!(
        "compact layout      {} (median of 5): {} segments, {} bytes ({:.2} MiB)",
        ms(median(whole)),
        compact.segments.len(),
        compact.bytes(),
        compact.bytes() as f64 / 1024.0 / 1024.0
    );
    let began = Instant::now();
    let mut lanes = 0;
    for row in 0..compact.rows.len() {
        lanes += compact.through(row).count();
    }
    println!(
        "compact lanes       all rows read in {} ({:.2} µs per row)",
        ms(began.elapsed()),
        began.elapsed().as_secs_f64() * 1e6 / compact.rows.len() as f64
    );
    assert!(lanes > 0);

    let head = graph::head_of(&history, "HEAD").expect("HEAD");
    let mut times = Vec::new();
    let mut count = 0;
    for _ in 0..5 {
        let began = Instant::now();
        let branch = graph::branch(&history, head);
        times.push(began.elapsed());
        count = branch.len();
    }
    println!(
        "branch filter HEAD  {} commits, {} with the compact graph",
        count,
        ms(median(times))
    );
    let mut times = Vec::new();
    for _ in 0..5 {
        let began = Instant::now();
        let author = graph::author(&history, 3);
        times.push(began.elapsed());
        count = author.len();
    }
    println!(
        "author filter       {} commits, {} (flat list)",
        count,
        ms(median(times))
    );
    println!();
}
