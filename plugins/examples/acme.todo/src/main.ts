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
import { finder, marksOf, matches, type Mark } from "./marks.ts";
import { MOST_FILES, isCode, lookAtFiles, lookAtProject, type Found } from "./scan.ts";

const LIST = "acme.todo.list";
const TOGGLE = "acme.todo.toggle";
const REFRESH = "acme.todo.refresh";
/** Looks again at the files of its argument `paths`: the work of an event, which has 50 ms. */
const LOOK_AGAIN = "acme.todo.look-again";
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
        case LOOK_AGAIN: {
          const paths = pathsOf(args);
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
        case "saved":
        case "changed": {
          const path = event.val.path;
          const text = documents.text(path);
          if (text !== undefined && isCode(path)) {
            mark(path, text.text, words());
            show();
          }
          return;
        }
        case "closed":
          // The edits that were not saved are gone: the file on the disk is what counts.
          commands.execute(LOOK_AGAIN, [{ name: "paths", value: { tag: "texts", val: [event.val] } }]);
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
          if (changed.length > 0) {
            commands.execute(LOOK_AGAIN, [{ name: "paths", value: { tag: "texts", val: changed } }]);
          }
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
