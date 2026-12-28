// The headings of a Markdown text and which of them are below which: only strings, no service of the API.

export interface Heading {
  /** From 1 to 6: the number of `#`. */
  level: number;
  text: string;
  /** From zero, as the API counts lines. */
  line: number;
}

/** The headings of a text in their order. What is inside of a fenced block of code is not one. */
export function headingsOf(text: string): Heading[] {
  const found: Heading[] = [];
  let fence: string | undefined;
  text.split(/\r\n|\r|\n/).forEach((source, line) => {
    const mark = /^ {0,3}(`{3,}|~{3,})/.exec(source)?.[1];
    if (mark !== undefined && (fence === undefined || mark.startsWith(fence))) {
      fence = fence === undefined ? mark : undefined;
      return;
    }
    const heading = fence === undefined ? /^ {0,3}(#{1,6})[ \t]+(.+?)[ \t]*#*$/.exec(source) : null;
    if (heading?.[1] !== undefined && heading[2] !== undefined) {
      found.push({ level: heading[1].length, text: heading[2], line });
    }
  });
  return found;
}

/** The headings right below the one at `index`, or at the top of the file without it. A level that the text skips — `###`
 * after `#` — takes none away: the heading is below the nearest one above it. */
export function below(headings: readonly Heading[], index: number | undefined): number[] {
  const level = index === undefined ? 0 : (headings[index]?.level ?? 0);
  const children: number[] = [];
  let nearest = Number.POSITIVE_INFINITY;
  for (let at = index === undefined ? 0 : index + 1; at < headings.length; at++) {
    const heading = headings[at];
    if (heading === undefined || heading.level <= level) {
      break;
    }
    if (heading.level <= nearest) {
      children.push(at);
      nearest = heading.level;
    }
  }
  return children;
}
