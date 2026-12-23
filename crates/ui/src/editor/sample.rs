//! The scenes of the editors (`--scene`) and the texts of their benchmark: a file of the project of the scene in both
//! themes, and TypeScript of 10 000 and 200 000 lines written by [`typescript`] — the files of `0034` are written by the
//! benchmark of `main` the same way (`crates/app/benchmark/src/source.rs` of `main`), so the repository has none.

use std::fmt::Write as _;

use webcyclone_core::documents::{
    ReadFile, Stamp, disk,
    editorconfig::DEFAULT_INDENTATION,
    text_file::{Encoding, LineBreak, TextFile},
};

use super::requests::Opened;
use crate::window::{State, set_dark};

/// The file of the project of the scenes (`crates/app/tests/fixtures/sample`) that the scenes `r3-editor…` open.
pub const SAMPLE_FILE: &str = "src/greet.ts";

/// The scene of a file of the project in front, in the theme of an appearance.
pub fn open_sample(s: &mut State, dark: bool) {
    set_dark(s, dark);
    let Some(project) = &s.project else {
        return;
    };
    let Ok(file) = project.paths.absolute(SAMPLE_FILE) else {
        return;
    };
    let Ok(read) = disk::read(&file, SAMPLE_FILE) else {
        return;
    };
    let opened = Opened {
        name: SAMPLE_FILE.into(),
        file,
        read,
        indentation: DEFAULT_INDENTATION,
        end_of_line: None,
    };
    let id = super::open(&mut s.editor, opened);
    super::bring_to_front(&mut s.editor, id);
}

/// The scene of a long file in front: `lines` lines of [`typescript`], in memory, not on the disk (the benchmark).
pub fn open_generated(s: &mut State, lines: usize) {
    open_text(s, &format!("benchmark/lines-{lines}.ts"), typescript(lines));
}

/// A text in front as the file `name` of the project, in memory, not on the disk: the editor of the scene does not look
/// for it there.
pub fn open_text(s: &mut State, name: &str, text: String) {
    let Some(project) = &s.project else {
        return;
    };
    // A plugin that hears of the document asks the settings what it may do (docs/decisions/0120): a scene opens it right
    // after the project, before the files of the person are read.
    let _ = project.configuration_read.recv_blocking();
    let read = ReadFile {
        stamp: Stamp {
            id: None,
            size: text.len() as u64,
            modified: None,
        },
        hash: disk::hash(text.as_bytes()),
        file: TextFile {
            text,
            encoding: Encoding::Utf8,
            line_break: Some(LineBreak::Lf),
            mixed_line_breaks: false,
        },
    };
    let opened = Opened {
        file: project.root.join(name),
        name: name.into(),
        read,
        indentation: DEFAULT_INDENTATION,
        end_of_line: None,
    };
    if let Some(link) = &s.editor.link {
        link.disk.close();
    }
    let id = super::open(&mut s.editor, opened);
    super::bring_to_front(&mut s.editor, id);
}

/// Exactly `lines` lines of TypeScript as in a module of a product, always the same: comments of documentation,
/// regular expressions, templates, text that is not ASCII.
pub fn typescript(lines: usize) -> String {
    let mut text = String::new();
    let mut count = 0;
    let mut number = 0;
    while count < lines {
        for line in block(number).lines() {
            if count == lines {
                break;
            }
            text.push_str(line);
            text.push('\n');
            count += 1;
        }
        number += 1;
    }
    text
}

fn block(n: usize) -> String {
    let mut block = String::new();
    let _ = write!(
        block,
        r#"/**
 * Rows of the table {n}: what the server sends for one page of the report.
 * Строки таблицы {n}, как их присылает сервер 🚀, страница за страницей.
 */
export interface Row{n} extends Identified<string>, Priced {{
  readonly id: string;
  readonly title: string; // as it is shown, with the spaces around it
  readonly price: number; // without the tax
}}

export const LIMIT_{n} = {n};
const PATTERN_{n} = /^[a-z][a-z0-9]+(?:-[a-z0-9]+)*-{n}$/u;
export class Table{n} extends Table<Row{n}> {{
  private readonly rows = new Map<string, Row{n}>();
  async load(signal?: AbortSignal): Promise<number> {{
    const response = await this.source.query(QUERY_{n}, {{ signal, retries: 3 }});
    return this.rows.size;
  }}
}}

export function total{n}(rows: readonly Row{n}[], tax = 0.2): string {{
  const sum = rows.reduce((total, row) => total + row.price * (1 + tax), 0);
  return `${{TITLE_{n}}}: ${{sum.toFixed(2)}} of ${{rows.length}} rows, налог ${{tax}}`;
}}
"#
    );
    block
}
