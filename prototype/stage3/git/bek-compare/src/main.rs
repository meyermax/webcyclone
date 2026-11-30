//! Compares the order of bek.rs (OpenIDEA) with `git rev-list --topo-order` and `--date-order` on one repository:
//! what the order looks like as a graph, and what it costs.
//!
//!     cp <openidea clone>/crates/ide-vcs/src/bek.rs src/   # not committed, see .gitignore
//!     cargo run --release -- <repository>
//!
//! Width of the graph: how many edges (child above, parent below) cross the border between two rows, the most
//! and on average. Continuity: how often the next row is the first parent of the row above.

mod bek;

use std::{collections::HashMap, process::Command, time::Instant};

fn git(dir: &str, args: &[&str]) -> String {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output().expect("git");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).expect("utf-8")
}

struct Metrics {
    topological: bool,
    continuity: f64,
    width_max: usize,
    width_mean: f64,
    edge_mean: f64,
    edges_over_100: usize,
}

fn metrics(order: &[usize], parents: &[Vec<usize>]) -> Metrics {
    let n = order.len();
    let mut position = vec![0usize; n];
    for (row, &node) in order.iter().enumerate() {
        position[node] = row;
    }
    let mut topological = true;
    let mut delta = vec![0i64; n + 1];
    let mut total = 0usize;
    let mut edges = 0usize;
    let mut long = 0usize;
    for (node, ps) in parents.iter().enumerate() {
        for &p in ps {
            let (c, q) = (position[node], position[p]);
            if c >= q {
                topological = false;
                continue;
            }
            delta[c] += 1;
            delta[q] -= 1;
            total += q - c;
            edges += 1;
            if q - c > 100 {
                long += 1;
            }
        }
    }
    let mut width = 0i64;
    let mut width_max = 0i64;
    let mut width_sum = 0i64;
    for d in delta.iter().take(n) {
        width += d;
        width_max = width_max.max(width);
        width_sum += width;
    }
    let continued = (0..n - 1).filter(|&row| parents[order[row]].first() == Some(&order[row + 1])).count();
    Metrics {
        topological,
        continuity: continued as f64 / (n - 1) as f64,
        width_max: width_max as usize,
        width_mean: width_sum as f64 / n as f64,
        edge_mean: total as f64 / edges.max(1) as f64,
        edges_over_100: long,
    }
}

fn main() {
    let dir = std::env::args().nth(1).expect("repository");
    let tips = ["--branches", "--tags", "--remotes", "HEAD"];
    let mut args = vec!["rev-list", "--topo-order", "--parents"];
    args.extend(tips);
    let topo_text = git(&dir, &args);
    let mut ids: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut raw_parents: Vec<Vec<String>> = Vec::new();
    for line in topo_text.lines() {
        let mut parts = line.split(' ');
        let id = parts.next().unwrap().to_owned();
        index.insert(id.clone(), ids.len());
        ids.push(id);
        raw_parents.push(parts.map(str::to_owned).collect());
    }
    let n = ids.len();
    let parents: Vec<Vec<usize>> = raw_parents.iter().map(|ps| ps.iter().filter_map(|p| index.get(p).copied()).collect()).collect();
    let mut args = vec!["log", "--format=%H %ct"];
    args.extend(tips);
    let mut times = vec![0i64; n];
    for line in git(&dir, &args).lines() {
        let (id, time) = line.split_once(' ').unwrap();
        if let Some(&i) = index.get(id) {
            times[i] = time.parse().unwrap();
        }
    }
    let mut args = vec!["rev-list", "--date-order"];
    args.extend(tips);
    let date: Vec<usize> = git(&dir, &args).lines().map(|id| index[id]).collect();
    let topo: Vec<usize> = (0..n).collect();

    // The heads and their priority, as OpenIDEA's history.rs gives them to bek::sort.
    let head = git(&dir, &["rev-parse", "HEAD"]).trim().to_owned();
    let mut labels: HashMap<usize, Vec<(u8, String)>> = HashMap::new();
    labels.entry(index[&head]).or_default().push((0, "HEAD".into()));
    for line in git(&dir, &["for-each-ref", "--format=%(refname) %(objectname) %(*objectname)", "refs/heads", "refs/remotes", "refs/tags"]).lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        let target = if parts[2].is_empty() { parts[1] } else { parts[2] };
        let Some(&i) = index.get(target) else { continue };
        let name = parts[0];
        let rank = if name == "refs/heads/main" || name == "refs/heads/master" {
            1
        } else if name.starts_with("refs/tags/") {
            4
        } else if name.starts_with("refs/remotes/") {
            3
        } else {
            2
        };
        labels.entry(i).or_default().push((rank, name.into()));
    }
    let mut children = vec![0usize; n];
    for ps in &parents {
        for &p in ps {
            children[p] += 1;
        }
    }
    let mut heads: Vec<usize> = (0..n).filter(|&i| children[i] == 0 || labels.contains_key(&i)).collect();
    let priority = |i: usize| labels.get(&i).and_then(|l| l.iter().min().cloned()).unwrap_or((5, ids[i].clone()));
    heads.sort_by_key(|&i| (priority(i), i));

    let mut runs = Vec::new();
    let mut bek_order = Vec::new();
    for _ in 0..5 {
        let began = Instant::now();
        bek_order = bek::sort(&parents, &times, &heads);
        runs.push(began.elapsed().as_secs_f64() * 1000.0);
    }
    runs.sort_by(f64::total_cmp);

    let same_as_topo = bek_order.iter().zip(&topo).filter(|(a, b)| a == b).count();
    let same_as_date = bek_order.iter().zip(&date).filter(|(a, b)| a == b).count();
    let first_diff_topo = bek_order.iter().zip(&topo).position(|(a, b)| a != b).unwrap_or(n);
    println!("{dir}: {n} commits, {} heads; bek::sort median {:.1} ms, worst {:.1} ms (5 runs)", heads.len(), runs[2], runs[4]);
    println!("bek = topo at {same_as_topo} of {n} rows (first difference at row {first_diff_topo}), bek = date at {same_as_date}");
    println!("| Порядок | Топологический | Строк, где следующая — первый родитель | Ширина графа: максимум | Ширина: в среднем | Средняя длина ребра, строк | Рёбер длиннее 100 строк |");
    println!("| --- | :-: | --: | --: | --: | --: | --: |");
    for (name, order) in [("git --topo-order", &topo), ("git --date-order", &date), ("bek.rs", &bek_order)] {
        let m = metrics(order, &parents);
        println!(
            "| {name} | {} | {:.1} % | {} | {:.1} | {:.1} | {} |",
            if m.topological { "да" } else { "нет" },
            m.continuity * 100.0,
            m.width_max,
            m.width_mean,
            m.edge_mean,
            m.edges_over_100
        );
    }
}
