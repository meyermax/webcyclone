//! AG-7, AG-8, QA-2: the guide of the SDK and the READMEs of the examples show code that runs — each block of code
//! in them is a part of a file of an example or of the template, word for word, so an edit of the code that is not
//! made in the text fails here (docs/decisions/0082). The examples themselves are tested by the other tests.

use super::*;

/// The fenced blocks of a Markdown text, without their fences: (the line of the fence, the language, the code).
fn blocks(markdown: &str) -> Vec<(usize, String, String)> {
    let mut found = Vec::new();
    let mut open: Option<(usize, String, String)> = None;
    for (number, line) in markdown.lines().enumerate() {
        match (&mut open, line.strip_prefix("```")) {
            (None, Some(language)) => {
                open = Some((number + 1, language.trim().to_owned(), String::new()))
            }
            (Some(_), Some("")) => found.extend(open.take()),
            (Some((_, _, code)), _) => {
                code.push_str(line);
                code.push('\n');
            }
            (None, None) => {}
        }
    }
    assert!(open.is_none(), "a block is not closed");
    found
}

/// The texts of the files of the folders, by their paths; not the READMEs, whose blocks are checked.
fn texts(folders: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut texts = Vec::new();
    let mut pending = folders.to_vec();
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == "README.md") {
                continue;
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                texts.push((path, text));
            }
        }
    }
    texts
}

/// AG-7, AG-8: every block of code of `plugin-sdk/README.md` and of the READMEs of the examples is in a file of the
/// examples or of the template as it is written; a README of an example shows its own files.
#[test]
fn ag7_ag8_every_block_of_code_of_the_readmes_is_a_part_of_a_file_of_an_example() {
    let template = source_of(TEMPLATE);
    let mut readmes = vec![(repository().join("plugin-sdk/README.md"), {
        let mut all: Vec<PathBuf> = EXAMPLES.iter().map(|id| source_of(id)).collect();
        all.push(template.clone());
        all
    })];
    for id in EXAMPLES {
        readmes.push((source_of(id).join("README.md"), vec![source_of(id)]));
    }
    let mut checked = 0;
    for (readme, folders) in readmes {
        let markdown = std::fs::read_to_string(&readme).unwrap();
        let files = texts(&folders);
        let found = blocks(&markdown);
        assert!(!found.is_empty(), "{} shows no code", readme.display());
        for (line, language, code) in found {
            assert!(
                files.iter().any(|(_, text)| text.contains(&code)),
                "{}:{line}: the block of {language} is in no file of {:?}:\n{code}",
                readme.display(),
                folders
            );
            checked += 1;
        }
    }
    println!("{checked} blocks of code");
}

/// The reader of blocks: a block is the lines between its fences, the language is the word after the first one.
#[test]
fn ag7_the_blocks_of_a_readme_are_read_whole() {
    let markdown = "Text\n```toml\nid = \"a.b\"\n\n[x]\n```\nmore\n```ts\nlet a = 1;\n```\n";
    let found = blocks(markdown);
    assert_eq!(
        found,
        [
            (2, "toml".to_owned(), "id = \"a.b\"\n\n[x]\n".to_owned()),
            (8, "ts".to_owned(), "let a = 1;\n".to_owned()),
        ]
    );
}
