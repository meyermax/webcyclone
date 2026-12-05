// The calls of `console.log` in a text. Only strings here, no service of the API: the rule is easy to read and to
// change.
import type { Range } from "webcyclone:plugin";

/** What the rule looks for. */
export const CALL = "console.log";

export interface Call {
  /** The words `console.log`. */
  range: Range;
  /** Its line is the call and nothing else: removing the line removes the call and only it. */
  alone: boolean;
}

/** The calls of a text; not the ones after `//` on their line. */
export function callsIn(text: string): Call[] {
  const lines = text.split(/\r\n|\r|\n/);
  return callsInLines(lines, 0, lines.length - 1);
}

/** The calls of the lines `from` to `to`: what a change of a document looks at again. */
export function callsInLines(lines: readonly string[], from: number, to: number): Call[] {
  const calls: Call[] = [];
  for (let index = from; index <= to && index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    const found = /\bconsole\.log\s*\(/g;
    for (let match = found.exec(line); match !== null; match = found.exec(line)) {
      const before = line.slice(0, match.index);
      if (before.includes("//")) {
        break;
      }
      const end = closing(line, match.index + match[0].length - 1);
      const alone = before.trim() === "" && end >= 0 && /^\s*;?\s*$/.test(line.slice(end + 1));
      const start = { line: index, character: match.index };
      calls.push({ range: { start, end: { line: index, character: match.index + CALL.length } }, alone });
    }
  }
  return calls;
}

/** Where the parenthesis that opens at `open` closes on the line, strings aside; -1 when it does not. */
function closing(line: string, open: number): number {
  let depth = 0;
  let quote: string | undefined;
  for (let at = open; at < line.length; at += 1) {
    const char = line[at];
    if (quote !== undefined) {
      if (char === "\\") {
        at += 1;
      } else if (char === quote) {
        quote = undefined;
      }
    } else if (char === '"' || char === "'" || char === "`") {
      quote = char;
    } else if (char === "(") {
      depth += 1;
    } else if (char === ")") {
      depth -= 1;
      if (depth === 0) {
        return at;
      }
    }
  }
  return -1;
}
