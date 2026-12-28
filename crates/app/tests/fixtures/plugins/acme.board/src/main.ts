// The code of the plugin of the tests, see plugin.toml.
import {
  ApiError,
  decorations,
  diagnostics,
  documents,
  notifications,
  search,
  settings,
  statusBar,
  toolWindows,
  type Argument,
  type FormContent,
  type ListItem,
  type Plugin,
  type TableRow,
  type TreeNode,
} from "webcyclone:plugin";

interface Task {
  id: string;
  title: string;
  group: string;
  days: number;
  done: boolean;
}

const tasks: Task[] = [
  { id: "cart", title: "Count the cart again", group: "shop", days: 3, done: false },
  { id: "money", title: "Round the money", group: "shop", days: 1, done: true },
  { id: "login", title: "Remember the login", group: "people", days: 8, done: false },
];
const PEOPLE = ["Ada", "Grace", "Edsger"];
let broken = false;

const text = (value: string) => ({ tag: "data" as const, val: value });
const picture = (name: string) => ({ tag: "picture" as const, val: `icons/${name}.svg` });

function argument(args: readonly Argument[], name: string): string | undefined {
  const value = args.find((it) => it.name === name)?.value;
  return value === undefined ? undefined : String(value.val);
}

function show(): void {
  for (const window of ["tasks", "people", "sizes", "notes", "new"]) {
    toolWindows.refresh(`acme.board.${window}`, undefined);
  }
  statusBar.update("acme.board.left", {
    text: { key: "status.left", arguments: [{ name: "count", value: String(tasks.filter((it) => !it.done).length) }] },
    tooltip: { key: "status.tooltip", arguments: [] },
    level: "normal",
    command: "acme.board.toggle-tasks",
    icon: picture("board"),
  });
}

function finish(id: string | undefined, done: boolean): void {
  const task = tasks.find((it) => it.id === id);
  if (task === undefined) {
    return;
  }
  task.done = done;
  if (done) {
    notifications.show("acme.board.finished-one", [{ name: "task", value: task.title }]);
  }
  show();
}

function works(): void {
  if (broken) {
    throw new ApiError({ code: "acme.board.broken", message: "the board fell off the wall", fix: "hang it again" });
  }
}

function check(path: string): void {
  const now = documents.text(path);
  if (now === undefined) {
    return;
  }
  const level = settings.get("acme.board.level");
  const severity = level.tag === "text" && level.val === "error" ? "error" : "warning";
  const found = now.text.split("\n").flatMap((line, index) => {
    const at = line.indexOf("FIXME");
    return at < 0 ? [] : [{ start: { line: index, character: at }, end: { line: index, character: at + 5 } }];
  });
  diagnostics.publish("acme.board.checks", path, now.version, found.map((range) => ({
    range, severity: severity as "warning" | "error", message: "Left to fix", code: "fixme", source: "board", tags: [], related: [],
  })));
  decorations.set("acme.board.marks", path, now.version, found.map((range) => ({
    range,
    kind: { tag: "gutter-icon" as const, val: { icon: picture("board"), tooltip: { key: "marks.fixme", arguments: [] } } },
  })));
}

// Woken, it looks at what is open: the event that woke it may have come before it was loaded.
function checkAll(): void {
  for (const document of documents.openDocuments()) {
    check(document.path);
  }
}
checkAll();

export default {
  commandHandler: {
    run(command, args) {
      const name = command.slice("acme.board.".length);
      if (name.startsWith("toggle-")) {
        toolWindows.toggle(`acme.board.${name.slice("toggle-".length)}`);
        return;
      }
      switch (name) {
        case "refresh":
          broken = false;
          show();
          return;
        case "finish":
          finish(argument(args, "element"), true);
          return;
        case "finished":
          notifications.show("acme.board.late", [{ name: "count", value: "1" }]);
          return;
        case "create": {
          const title = argument(args, "title") ?? "";
          tasks.push({ id: `new-${tasks.length}`, title, group: "shop", days: Number(argument(args, "days") ?? 0), done: false });
          show();
          return;
        }
        case "clear":
          tasks.length = 0;
          show();
          return;
        case "break":
          broken = true;
          show();
          return;
        case "loop":
          for (;;) {
            // The limit of a command ends it.
          }
        case "check":
          check(argument(args, "path") ?? "");
          return;
      }
    },
  },
  toolWindowHandler: {
    treeChildren(_window, parent): TreeNode[] {
      works();
      const node = (id: string, label: string, more: Partial<TreeNode>): TreeNode => ({
        id, label: text(label), matches: [], expandable: false, expanded: false, busy: false, ...more,
      });
      if (parent === undefined) {
        const groups = [...new Set(tasks.map((it) => it.group))];
        return groups.map((it) => node(it, it === "shop" ? "Shop" : "People", {
          expandable: true, expanded: true, icon: { tag: "directory" }, detail: String(tasks.filter((task) => task.group === it).length),
        }));
      }
      return tasks.filter((it) => it.group === parent).map((it) => node(it.id, it.title, { check: it.done, icon: picture("task"), detail: `${it.days} days` }));
    },
    listItems(): ListItem[] {
      works();
      return tasks.length === 0 ? [] : PEOPLE.map((it) => ({ id: it, label: text(it), matches: [], icon: picture("person"), detail: it === "Ada" ? "owner" : undefined }));
    },
    text(): string {
      works();
      return tasks.map((it) => `${it.done ? "[x]" : "[ ]"} ${it.title}`).join("\n");
    },
    tableRows(_window, sort, first, count) {
      works();
      const sorted = [...tasks];
      if (sort !== undefined) {
        sorted.sort((a, b) => (sort.by === "days" ? a.days - b.days : a.title.localeCompare(b.title)) * (sort.descending ? -1 : 1));
      }
      const rows = sorted.slice(first, first + count).map((it): TableRow => ({
        id: it.id,
        cells: [
          { tag: "icon", val: { icon: it.done ? picture("done") : { tag: "severity", val: "warning" }, label: text(it.done ? "Finished" : "To do") } },
          { tag: "label", val: text(it.title) },
          { tag: "number", val: it.days },
          { tag: "check", val: it.done },
        ],
      }));
      return { total: sorted.length, first, rows };
    },
    form(): FormContent {
      works();
      return {
        fields: [
          { id: "title", labelKey: "fields.title", descriptionKey: "fields.title-help", required: true, kind: { tag: "text", val: { value: "", placeholderKey: "fields.title-empty" } } },
          { id: "days", labelKey: "fields.days", required: false, kind: { tag: "number", val: { value: 5, min: 1, max: 30, integer: true } } },
          { id: "urgent", labelKey: "fields.urgent", required: false, kind: { tag: "check", val: false } },
          { id: "person", labelKey: "fields.person", required: false, kind: { tag: "choice", val: { value: "Ada", choices: PEOPLE.map((it) => ({ value: it, label: text(it) })) } } },
        ],
        submit: { titleKey: "fields.create", command: "acme.board.create" },
      };
    },
    event(_window, event) {
      if (event.tag === "checked") {
        finish(event.val.element, event.val.checked);
      }
    },
  },
  documentHandler: {
    event(event) {
      if (event.tag === "opened" || event.tag === "changed") {
        check(event.val.path);
      } else if (event.tag === "lost") {
        checkAll();
      }
    },
  },
  languageHandler: {
    codeActions(_provider, document, range) {
      const line = documents.text(document.path)?.text.split("\n")[range.start.line] ?? "";
      return line.includes("FIXME") ? [{ title: "Take the mark out", kind: "quick-fix", preferred: true, data: String(range.start.line) }] : [];
    },
    resolveCodeAction(_provider, document, data) {
      const now = documents.text(document.path);
      const line = Number(data);
      const at = now?.text.split("\n")[line]?.indexOf("FIXME") ?? -1;
      return now === undefined || at < 0
        ? []
        : [{ path: document.path, version: now.version, edits: [{ range: { start: { line, character: at }, end: { line, character: at + 5 } }, newText: "" }] }];
    },
  },
  searchHandler: {
    search(_source, query) {
      const found = tasks.filter((it) => it.title.toLowerCase().includes(query.text.toLowerCase()));
      search.add(query.run, found.map((it) => ({
        label: it.title, matches: [], detail: "Task Board", icon: picture("task"), rank: 0,
        target: { tag: "command", val: { command: "acme.board.toggle-tasks", arguments: [] } },
      })));
    },
  },
  settingsHandler: { changed: () => show() },
} satisfies Plugin;
