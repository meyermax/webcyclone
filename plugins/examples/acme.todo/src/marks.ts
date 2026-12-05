// The marks in a text. Only strings here, no service of the API: the rules are easy to read and to change.
import type { Span } from "webcyclone:plugin";

/** A word such as TODO and the rest of its line. */
export interface Mark {
  /** The file, as the API names it: relative to the root of the project, `/` between the names. */
  path: string;
  /** From zero, as the positions of the API count. */
  line: number;
  /** UTF-16 code units from the start of the line, as the positions of the API count. */
  character: number;
  /** The word that starts the mark. */
  word: string;
  /** From the word to the end of the line, without the end of a block comment. */
  text: string;
}

/** What finds any of the words as a whole word, letter case as written; `undefined` when there is no word. */
export function finder(words: readonly string[]): RegExp | undefined {
  const escaped = words
    .map((word) => word.trim())
    .filter((word) => word !== "")
    .map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return escaped.length === 0 ? undefined : new RegExp(`\\b(?:${escaped.join("|")})\\b`);
}

/** The first mark of each line of a text. */
export function marksOf(path: string, text: string, finder: RegExp): Mark[] {
  const lines = text.split(/\r\n|\r|\n/);
  return marksInLines(path, lines, 0, lines.length - 1, finder);
}

/** The first mark of each of the lines `from` to `to`: what a change of a document looks at again. */
export function marksInLines(path: string, lines: readonly string[], from: number, to: number, finder: RegExp): Mark[] {
  const marks: Mark[] = [];
  for (let index = from; index <= to && index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    const found = finder.exec(line);
    if (found === null) {
      continue;
    }
    const rest = line.slice(found.index).replace(/\s*(\*\/|-->)?\s*$/, "");
    marks.push({ path, line: index, character: found.index, word: found[0], text: rest });
  }
  return marks;
}

/** Where the text has the query, letter case aside: the parts of a label that Search Everywhere shows. */
export function matches(text: string, query: string): Span[] {
  const at = text.toLowerCase().indexOf(query.trim().toLowerCase());
  return at < 0 ? [] : [{ start: at, end: at + query.trim().length }];
}
