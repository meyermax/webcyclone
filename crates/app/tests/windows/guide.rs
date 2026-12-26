//! What a person reads first is right: the keys of `GUIDE.md` are the ones of this build, and the links of it and of
//! `README.md` lead to files that are there (webcyclone-23y.3.4). A key stands in the guide with the command it is of, which
//! no reader sees: `⌘K`<!-- git.commit -->.

use std::{fs, path::Path};

use webcyclone_ui::shell::stripes::keys_text;

use crate::support;

/// The files of the repository.
fn root() -> &'static Path {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"));
    app.ancestors().nth(2).expect("crates/app is in the root")
}

/// The pieces of code in a text of Markdown, each with the comment right after it.
fn pieces(text: &str) -> Vec<(&str, Option<&str>)> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let after = &rest[start..];
        let ticks = after.len() - after.trim_start_matches('`').len();
        let (fence, inside) = after.split_at(ticks);
        let Some(end) = inside.find(fence) else {
            break;
        };
        rest = &inside[end + ticks..];
        let comment = rest.strip_prefix("<!-- ");
        let comment = comment.and_then(|comment| comment.split_once(" -->"));
        pieces.push((inside[..end].trim(), comment.map(|(command, _)| command)));
    }
    pieces
}

/// UI-1: every key of the guide is one that its command has, and no key stands without its command.
#[test]
fn ui1_the_guide_has_the_keys_of_the_build() {
    let guide = fs::read_to_string(root().join("GUIDE.md")).expect("the guide");
    let project = support::project();
    let rt = super::window(&project);
    let keymap = rt
        .state
        .project
        .as_ref()
        .expect("the project")
        .keymap
        .keymap();
    let mut wrong = Vec::new();
    let mut count = 0;
    for (keys, command) in pieces(&guide) {
        let Some(command) = command else {
            if keys.contains(['⌘', '⌥', '⇧', '⌃']) {
                wrong.push(format!("{keys}: of which command?"));
            }
            continue;
        };
        count += 1;
        let has: Vec<_> = keymap.shortcuts(command).iter().map(keys_text).collect();
        if !has.iter().any(|has| has == keys) {
            wrong.push(format!(
                "{command}: the guide has {keys}, the build {has:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(count > 100, "{count}");
}

/// The links of the first two pages lead to files of the repository, and to headings of the guide that are there.
#[test]
fn the_links_of_the_first_pages_lead_somewhere() {
    let read = |page: &str| fs::read_to_string(root().join(page)).expect("the page");
    // As GitHub names them.
    let headings = |page: &str| -> Vec<String> {
        let text = read(page);
        let headings = text.lines().filter_map(|line| line.strip_prefix("## "));
        let names = headings.map(|heading| {
            let heading = heading.to_lowercase();
            let kept = heading.chars();
            kept.filter(|sign| sign.is_alphanumeric() || matches!(sign, ' ' | '-'))
                .map(|sign| if sign == ' ' { '-' } else { sign })
                .collect()
        });
        names.collect()
    };
    let mut count = 0;
    for page in ["README.md", "GUIDE.md"] {
        for link in read(page).split("](").skip(1) {
            let link = link.split(')').next().unwrap_or_default();
            if link.starts_with("https://") {
                continue;
            }
            count += 1;
            let (path, heading) = link.split_once('#').unwrap_or((link, ""));
            assert!(root().join(path).exists(), "{page}: {link}");
            if !heading.is_empty() {
                let known = headings(if path.is_empty() { page } else { path });
                assert!(
                    known.iter().any(|known| known == heading),
                    "{page}: {link}, of {known:?}"
                );
            }
        }
    }
    assert!(count > 20, "{count}");
}
