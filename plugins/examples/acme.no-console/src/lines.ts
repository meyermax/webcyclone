// The lines of the open documents as the plugin keeps them. An event of a change has 50 ms whatever the size of the
// file, so a listener does not read and look at the whole text at each key: it applies the edits of the event to its
// copy and looks again only at the lines they touched. The text is read whole when a document opens and when the
// plugin missed a change (the versions say so) — by a command that the event starts, which has 5 s: a file of
// thousands of lines takes longer than an event may.
import { documents, type DocumentChange } from "webcyclone:plugin";

/** The lines of an open document and the version they are of. */
export interface Lines {
  version: number;
  lines: string[];
}

/** What a change did to the lines: `first` to `last` are new, the lines after them moved by `moved`; `whole`: they
 * were read anew, so every line is new. */
export interface Changed {
  first: number;
  last: number;
  moved: number;
  whole: boolean;
}

const copies = new Map<string, Lines>();
/** The documents whose text a command reads whole now. */
const reading = new Set<string>();

export function split(text: string): string[] {
  return text.split(/\r\n|\r|\n/);
}

/** Whether the text of the document is to be read whole now: once, until the command that reads it has. */
export function toRead(path: string): boolean {
  copies.delete(path);
  if (reading.has(path)) {
    return false;
  }
  reading.add(path);
  return true;
}

/** The lines of the document read whole, by a command: when it opens, or when the plugin missed a change. */
export function readWhole(path: string): Lines | undefined {
  reading.delete(path);
  const text = documents.text(path);
  if (text === undefined) {
    copies.delete(path);
    return undefined;
  }
  const lines = { version: text.version, lines: split(text.text) };
  copies.set(path, lines);
  return lines;
}

/** The document is closed: its copy goes. */
export function forget(path: string): void {
  copies.delete(path);
}

/** Applies a change to the copy of its document. `undefined`: the copy is not the one the change follows — the
 * plugin missed something, or a read is under way — and the text is to be read whole (`toRead`). */
export function follow(change: DocumentChange): { lines: Lines; changed: Changed } | undefined {
  const copy = copies.get(change.path);
  if (copy !== undefined && change.version <= copy.version) {
    // The copy has it already: it was read after the change.
    return { lines: copy, changed: { first: 0, last: -1, moved: 0, whole: false } };
  }
  if (copy === undefined || change.edits === undefined || change.previousVersion !== copy.version) {
    return undefined;
  }
  let first = Number.MAX_SAFE_INTEGER;
  let last = -1;
  let moved = 0;
  // Each range is in the text that the edits before it left.
  for (const edit of change.edits) {
    const { start, end } = edit.range;
    const head = (copy.lines[start.line] ?? "").slice(0, start.character);
    const tail = (copy.lines[end.line] ?? "").slice(end.character);
    const inserted = split(head + edit.newText + tail);
    const removed = end.line - start.line + 1;
    copy.lines.splice(start.line, removed, ...inserted);
    const delta = inserted.length - removed;
    // The lines changed before this edit, where they are now.
    if (first > end.line && first !== Number.MAX_SAFE_INTEGER) {
      first += delta;
    }
    if (last > end.line) {
      last += delta;
    }
    first = Math.min(first, start.line);
    last = Math.max(last, start.line + inserted.length - 1);
    moved += delta;
  }
  copy.version = change.version;
  return { lines: copy, changed: { first, last, moved, whole: false } };
}

/** What was found in the lines before a change, with what the changed lines have now: the finds before the changed
 * lines stay, the ones after them move with the lines, the ones in them are `fresh`. Each find says its line. */
export function merge<T>(before: readonly T[], changed: Changed, fresh: readonly T[], lineOf: (found: T) => number, moveTo: (found: T, line: number) => T): T[] {
  if (changed.whole) {
    return [...fresh];
  }
  const kept = before.filter((found) => lineOf(found) < changed.first);
  const after = before
    .filter((found) => lineOf(found) > changed.last - changed.moved)
    .map((found) => moveTo(found, lineOf(found) + changed.moved));
  return [...kept, ...fresh, ...after];
}
