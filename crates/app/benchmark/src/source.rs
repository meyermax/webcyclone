//! The files the editor is measured with. They are written by this code, so the repository does not have
//! them.

use std::fmt::Write as _;

/// A file of the project of the benchmark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceFile {
    /// Relative to the project.
    pub path: &'static str,
    pub lines: usize,
}

pub const EMPTY: SourceFile = SourceFile {
    path: "package-00/empty.ts",
    lines: 0,
};
pub const MEDIUM: SourceFile = SourceFile {
    path: "package-00/medium.ts",
    lines: 5_000,
};
pub const LARGE: SourceFile = SourceFile {
    path: "package-00/large.ts",
    lines: 100_000,
};

pub const FILES: [SourceFile; 3] = [EMPTY, MEDIUM, LARGE];

impl SourceFile {
    /// TypeScript of exactly this many lines, always the same: declarations as in a module of a product,
    /// with everything the highlighter treats in a way of its own (comments of JSDoc, regular expressions,
    /// templates, languages inside of templates, text that is not ASCII).
    pub fn text(self) -> String {
        let mut text = String::new();
        let mut number = 0;
        let mut lines = 0;
        while lines < self.lines {
            let block = block(number);
            for line in block.lines().take(self.lines - lines) {
                text.push_str(line);
                text.push('\n');
                lines += 1;
            }
            number += 1;
        }
        text
    }
}

fn block(number: usize) -> String {
    let mut block = String::new();
    let _ = write!(
        block,
        r#"/**
 * Rows of the table {number}: what the server sends for one page of the report.
 * Строки таблицы {number}, как их присылает сервер 🚀, страница за страницей.
 *
 * @see Table{number} keeps them, `total{number}` counts them
 */
export interface Row{number} extends Identified<string>, Priced {{
  readonly id: string;
  readonly title: string; // as it is shown, with the spaces around it
  readonly price: number; // without the tax
  readonly tags?: readonly string[];
  readonly parent?: Row{number} | null;
}}

export const LIMIT_{number} = {limit};
export const TITLE_{number}: string = translate("report.tables.table-{number}.title");
const PATTERN_{number} = /^[a-z][a-z0-9]+(?:-[a-z0-9]+)*-{number}$/u;
const QUERY_{number} = sql`SELECT id, title, price FROM table_{number} WHERE price > 10`;

// Вся таблица живёт в памяти, пока открыта страница отчёта.
export class Table{number} extends Table<Row{number}> implements Selectable<Row{number}> {{
  private readonly rows = new Map<string, Row{number}>();
  private selected: Row{number} | undefined = undefined;
  // Who uses a table gives it its source, the tests give it one of theirs.
  constructor(private readonly source: Source, limit: number = LIMIT_{number}) {{
    super(source.name, limit);
  }}
  /** Loads the rows that fit and returns how many of them there are. */
  async load(signal?: AbortSignal): Promise<number> {{
    const response = await this.source.query(QUERY_{number}, {{ signal, retries: 3 }});
    for (const row of response.rows as readonly Row{number}[]) {{
      if (!PATTERN_{number}.test(row.id) || this.rows.has(row.id)) {{
        continue; // a row of another table, or it came twice
      }}
      this.rows.set(row.id, {{ ...row, title: row.title.trim() }});
    }}
    return this.rows.size;
  }}
  /** The row with this id, or the one that was selected before. */
  select(id: string): Row{number} | undefined {{
    this.selected = this.rows.get(id) ?? this.selected;
    return this.selected;
  }}
}}

export function total{number}(rows: readonly Row{number}[], tax = 0.2): string {{
  const sum = rows.reduce((total, row) => total + row.price * (1 + tax), 0);
  return `${{TITLE_{number}}}: ${{sum.toFixed(2)}} of ${{rows.length}} rows, налог ${{tax}}`;
}}

export type Handler{number} = (row: Row{number}, index: number) => Promise<void> | void;
export const handlers{number} = new Set<Handler{number}>();
handlers{number}.add((row, index) => console.log("selected", index, row.title));

"#,
        limit = (number + 1) * 25
    );
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa1_a_file_has_as_many_lines_as_it_says_and_is_always_the_same() {
        for file in FILES {
            let text = file.text();
            assert_eq!(text.lines().count(), file.lines, "{}", file.path);
            assert_eq!(text, file.text());
            assert!(!text.contains('\r'));
        }
        assert_eq!(EMPTY.text(), "");
    }

    /// The editor takes files by their size: up to 256 KiB they were parsed on the main thread. The medium
    /// one has to be such a file, and nearly the largest one.
    #[test]
    fn qa1_the_files_have_the_sizes_the_editor_tells_apart() {
        const LIMIT: usize = 256 * 1024;
        let size = MEDIUM.text().len();
        assert!((LIMIT * 3 / 4..LIMIT).contains(&size), "{size}");
        assert!(LARGE.text().len() > 8 * LIMIT);
    }

    /// The benchmark types at the first empty line of the second half: it is between two declarations, and
    /// what comes next is whole.
    #[test]
    fn qa1_empty_lines_are_between_declarations() {
        let text = MEDIUM.text();
        let lines: Vec<&str> = text.lines().collect();
        let starts = ["export ", "/**", "// "];
        for (line, next) in lines.iter().zip(&lines[1..]) {
            let is_start = starts.iter().any(|start| next.starts_with(start));
            assert!(!line.is_empty() || is_start, "{next}");
        }
        assert!(lines.contains(&""));
    }
}
