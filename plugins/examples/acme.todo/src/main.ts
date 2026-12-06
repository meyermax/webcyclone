// Example 2: a tool window with a list — the TODO and FIXME marks of the files of the project (PL-6, PL-9, PL-10).
// The list follows the documents and the files of the project; Enter on a row opens its file at the mark; the
// button of the window looks at the project again; the status bar counts the marks; Search Everywhere finds them.
import {
  ApiError,
  commands,
  documents,
  notifications,
  search,
  settings,
  statusBar,
  toolWindows,
  type Argument,
  type ListItem,
  type Plugin,
  type SearchQuery,
  type SearchResult,
} from "webcyclone:plugin";
import { follow, forget, merge, readWhole, toRead, type Changed } from "./lines.ts";
import { finder, marksInLines, marksOf, matches, type Mark } from "./marks.ts";
import { MOST_FILES, isCode, lookAtFiles, lookAtProject, type Found } from "./scan.ts";

const LIST = "acme.todo.list";
const TOGGLE = "acme.todo.toggle";
const REFRESH = "acme.todo.refresh";
/** Looks again at the files that the events collected (`lookAgain`): the work of events, which have 50 ms each. */
const LOOK_AGAIN = "acme.todo.look-again";
/** Reads open documents whole, as they are now (`reading`): when they open and when the plugin missed a change. */
const READ = "acme.todo.read";
const COUNT = "acme.todo.count";
const UNREADABLE = "acme.todo.unreadable";
const PARTIAL = "acme.todo.partial";
const WORDS = "acme.todo.words";

/** The marks of each file that has any, by its path. */
const found = new Map<string, Mark[]>();
/** The whole project was looked at since the plugin woke. */
let looked = false;
/** A look at the whole project is started and has not ended. */
let looking = false;

/** Work that events leave to a command: they collect the paths here and one command takes all of them, not a command
 * an event. Closing a hundred tabs is a hundred events at once, and a plugin has at most 64 commands in flight and
 * 1000 that wait for their turn (`call.too-many`; README, "One command for many events"). */
class Later {
  private readonly command: string;
  private readonly paths = new Set<string>();
  /** When the command was started; it has not taken the paths yet. */
  private started: number | undefined;

  constructor(command: string) {
    this.command = command;
  }

  /** Adds paths and starts the command, unless one is started already: the paths added meanwhile go with it. */
  add(paths: Iterable<string>): void {
    for (const path of paths) {
      this.paths.add(path);
    }
    // A command that did not begin within the time a command waits for its turn is started again.
    const waits = this.started !== undefined && Date.now() - this.started < 10_000;
    if (waits || this.paths.size === 0) {
      return;
    }
    commands.execute(this.command, [{ name: "paths", value: { tag: "texts", val: [] } }]);
    this.started = Date.now();
  }

  /** The paths for the command that runs now; the ones that come later start it again. */
  take(): string[] {
    this.started = undefined;
    const paths = [...this.paths];
    this.paths.clear();
    return paths;
  }
}

const lookAgain = new Later(LOOK_AGAIN);
const reading = new Later(READ);

/** What finds the words of the setting. */
function words(): RegExp | undefined {
  const value = settings.get(WORDS);
  return finder(value.tag === "texts" ? value.val : []);
}

/** The marks of one file from its text. */
function mark(path: string, text: string, pattern: RegExp | undefined): void {
  const marks = pattern === undefined ? [] : marksOf(path, text, pattern);
  if (marks.length === 0) {
    found.delete(path);
  } else {
    found.set(path, marks);
  }
}

/** The marks of the lines of an open document that a change touched; the list shows them when they are not the
 * ones it shows. The rest of the file is not looked at again: an event has 50 ms whatever its size. */
function markLines(path: string, lines: readonly string[], changed: Changed, pattern: RegExp | undefined): void {
  if (!changed.whole && changed.last < changed.first) {
    return;
  }
  const fresh = pattern === undefined ? [] : marksInLines(path, lines, changed.first, changed.last, pattern);
  const before = found.get(path) ?? [];
  const marks = merge(before, changed, fresh, (mark) => mark.line, (mark, line) => ({ ...mark, line }));
  const same =
    marks.length === before.length &&
    marks.every((mark, index) => mark.line === before[index]?.line && mark.text === before[index]?.text);
  if (marks.length === 0) {
    found.delete(path);
  } else {
    found.set(path, marks);
  }
  if (!same) {
    show();
  }
}

/** The text of the document is read whole by the command `READ`, which has the time a long file takes. */
function readLater(path: string): void {
  if (toRead(path)) {
    reading.add([path]);
  }
}

/** Every mark, by path and line. */
function all(): Mark[] {
  const paths = [...found.keys()].sort();
  return paths.flatMap((path) => found.get(path) ?? []);
}

/** The list and the status bar show what is found now. */
function show(): void {
  toolWindows.refresh(LIST, undefined);
  statusBar.update(COUNT, {
    text: { key: "status.count", arguments: [{ name: "count", value: String(all().length) }] },
    tooltip: { key: "status.tooltip", arguments: [] },
    level: "normal",
    command: TOGGLE,
  });
}

/** Takes the texts that a look read; an open document may have changed meanwhile, so its text now wins. */
function keep(look: Found): void {
  const pattern = words();
  for (const [path, text] of look.texts) {
    mark(path, text, pattern);
  }
  for (const document of documents.openDocuments()) {
    const text = documents.text(document.path);
    if (text !== undefined && isCode(document.path)) {
      mark(document.path, text.text, pattern);
    }
  }
  if (look.problem !== undefined) {
    const { error } = look.problem;
    notifications.show(UNREADABLE, [{ name: "reason", value: `${error.message} (${error.code})` }]);
  }
  if (look.partial) {
    notifications.show(PARTIAL, [{ name: "count", value: String(MOST_FILES) }]);
  }
  show();
}

async function lookAtEverything(): Promise<void> {
  looking = true;
  try {
    const look = await lookAtProject();
    found.clear();
    keep(look);
    looked = true;
  } finally {
    looking = false;
  }
}

/** Starts a look at the whole project, once: the answer that needs it does not wait. */
function startLooking(): void {
  if (!looked && !looking) {
    looking = true;
    commands.execute(REFRESH, []);
  }
}

/** The paths of the argument `paths` of a command. */
function pathsOf(args: readonly Argument[]): string[] {
  const value = args.find((arg) => arg.name === "paths")?.value;
  return value?.tag === "texts" ? value.val : [];
}

/** Opens the file of a row with the word of its mark selected. */
function open(id: string): void {
  const colon = id.indexOf(":");
  const line = Number(id.slice(0, colon));
  const marked = found.get(id.slice(colon + 1))?.find((mark) => mark.line === line);
  if (marked === undefined) {
    return;
  }
  const integer = (val: number) => ({ tag: "integer" as const, val });
  commands.execute("editor.open-file", [
    { name: "path", value: { tag: "text", val: marked.path } },
    { name: "line", value: integer(marked.line) },
    { name: "character", value: integer(marked.character) },
    { name: "end-line", value: integer(marked.line) },
    { name: "end-character", value: integer(marked.character + marked.word.length) },
  ]);
}

function result(mark: Mark, query: SearchQuery): SearchResult | undefined {
  const parts = matches(mark.text, query.text);
  if (parts.length === 0) {
    return undefined;
  }
  const end = { line: mark.line, character: mark.character + mark.word.length };
  return {
    label: mark.text,
    matches: parts,
    detail: `${mark.path}:${mark.line + 1}`,
    icon: { tag: "file", val: mark.path },
    rank: 0,
    target: { tag: "location", val: { path: mark.path, range: { start: { line: mark.line, character: mark.character }, end } } },
  };
}

// Woken, it looks at the project and its open documents: the event that woke it may have come before it was loaded,
// and then it hears only that events were lost; what changed while it slept it was never told (README, "Woken, it
// reads the state").
startLooking();

export default {
  commandHandler: {
    async run(command, args) {
      switch (command) {
        case TOGGLE:
          toolWindows.toggle(LIST);
          return;
        case REFRESH:
          await lookAtEverything();
          return;
        case READ: {
          for (const path of [...reading.take(), ...pathsOf(args)]) {
            const lines = readWhole(path);
            if (lines !== undefined) {
              markLines(path, lines.lines, { first: 0, last: lines.lines.length - 1, moved: 0, whole: true }, words());
            }
          }
          return;
        }
        case LOOK_AGAIN: {
          const paths = [...lookAgain.take(), ...pathsOf(args)];
          const look = await lookAtFiles(paths);
          for (const path of paths) {
            found.delete(path);
          }
          keep(look);
          return;
        }
        default:
          throw new ApiError({
            code: "acme.todo.unknown-command",
            message: `the plugin has no code for the command ${command}`,
            fix: "handle the command in src/main.ts",
          });
      }
    },
  },
  toolWindowHandler: {
    listItems(): ListItem[] {
      startLooking();
      return all().map((mark) => ({
        id: `${mark.line}:${mark.path}`,
        label: { tag: "data", val: mark.text },
        matches: [],
        detail: `${mark.path}:${mark.line + 1}`,
        icon: { tag: "file", val: mark.path },
      }));
    },
    event(_window, event) {
      if (event.tag === "activated") {
        open(event.val);
      }
    },
  },
  documentHandler: {
    event(event) {
      startLooking();
      switch (event.tag) {
        case "opened":
          if (isCode(event.val.path)) {
            readLater(event.val.path);
          }
          return;
        case "changed": {
          // The lines the edits touched, not the whole text (README, "An edit looks at its lines").
          if (!isCode(event.val.path)) {
            return;
          }
          const followed = follow(event.val);
          if (followed === undefined) {
            readLater(event.val.path);
          } else {
            markLines(event.val.path, followed.lines.lines, followed.changed, words());
          }
          return;
        }
        case "closed":
          forget(event.val);
          // The edits that were not saved are gone: the file on the disk is what counts.
          lookAgain.add([event.val]);
          return;
        case "saved":
          // The text is the one the plugin follows.
          return;
        case "lost":
          keep({ texts: new Map(), partial: false });
          return;
        case "indentation-changed":
        case "selection-changed":
          return;
      }
    },
  },
  projectHandler: {
    event(event) {
      switch (event.tag) {
        case "files-changed": {
          const changed: string[] = [];
          for (const change of event.val) {
            if (change.kind === "deleted") {
              for (const path of found.keys()) {
                if (path === change.path || path.startsWith(`${change.path}/`)) {
                  found.delete(path);
                }
              }
            } else {
              changed.push(change.path);
            }
          }
          show();
          lookAgain.add(changed);
          return;
        }
        case "rescan":
          commands.execute(REFRESH, []);
          return;
        case "trust-changed":
          return;
      }
    },
  },
  settingsHandler: {
    changed(key) {
      if (key === WORDS) {
        commands.execute(REFRESH, []);
      }
    },
  },
  searchHandler: {
    async search(_source, query) {
      if (!looked) {
        await lookAtEverything();
      }
      const results = all().flatMap((mark) => result(mark, query) ?? []);
      for (let first = 0; first < Math.min(results.length, query.limit); first += 1000) {
        if (!search.add(query.run, results.slice(first, first + 1000))) {
          return; // cancelled, or there are enough
        }
      }
    },
  },
} satisfies Plugin;
