// Example 4: a tool window with a tree — the Markdown files of the project and their headings.
// The core draws the tree and asks for it a level at a time: the files when the window is shown, the headings of a file
// when a person expands it. So the plugin keeps nothing, and a project of many files costs what is in sight.
import {
  ApiError,
  commands,
  documents,
  project,
  settings,
  toolWindows,
  type Argument,
  type Plugin,
  type TreeNode,
} from "webcyclone:plugin";
import { below, headingsOf, type Heading } from "./headings.ts";

const TREE = "acme.headings.tree";
const TOGGLE = "acme.headings.toggle";
const REFRESH = "acme.headings.refresh";
const DEPTH = "acme.headings.depth";

/** Folders of tools and packages, not of the person; and every name that starts with a dot. */
const SKIPPED = new Set(["node_modules", "dist", "build", "out", "coverage", "target"]);
/** At most this many files are shown: a list longer than that is for a search. */
const MOST_FILES = 500;

/** The Markdown files of the project, in the order of their paths. It needs the permission to read the project. */
async function files(): Promise<string[]> {
  const found: string[] = [];
  const folders = [""];
  for (let folder = folders.pop(); folder !== undefined && found.length < MOST_FILES; folder = folders.pop()) {
    for (const entry of await project.readDirectory(folder)) {
      // A link is skipped: it may lead to a folder that is read already.
      if (entry.name.startsWith(".") || entry.symbolicLink) {
        continue;
      }
      const path = folder === "" ? entry.name : `${folder}/${entry.name}`;
      if (entry.kind === "directory" && !SKIPPED.has(entry.name)) {
        folders.push(path);
      } else if (entry.kind === "file" && documents.languageOf(path) === "markdown") {
        found.push(path);
      }
    }
  }
  return found.sort().slice(0, MOST_FILES);
}

/** The headings of a file as deep as the setting says: of the open document with its edits, else of the disk. */
async function headings(path: string): Promise<Heading[]> {
  const text = documents.text(path)?.text ?? (await documents.read(path));
  const value = settings.get(DEPTH);
  const depth = value.tag === "integer" ? value.val : 6;
  return headingsOf(text).filter((heading) => heading.level <= depth);
}

/** What a node stands for is in its id, so the plugin need not remember it: `docs/a.md`, or `12:docs/a.md` for the
 * heading on that line. The core names the node by its id when it asks for its children and when a person opens it. */
function idOf(path: string, line: number | undefined): string {
  return line === undefined ? `:${path}` : `${line}:${path}`;
}

function placeOf(id: string): { path: string; line: number | undefined } {
  const colon = id.indexOf(":");
  return { path: id.slice(colon + 1), line: colon === 0 ? undefined : Number(id.slice(0, colon)) };
}

function fileNode(path: string): TreeNode {
  const name = path.slice(path.lastIndexOf("/") + 1);
  return {
    id: idOf(path, undefined),
    label: { tag: "data", val: name },
    matches: [],
    detail: path === name ? undefined : path,
    icon: { tag: "file", val: path },
    expandable: true,
    expanded: false,
    busy: false,
    path,
  };
}

function headingNode(path: string, all: readonly Heading[], at: number): TreeNode[] {
  const heading = all[at];
  if (heading === undefined) {
    return [];
  }
  return [
    {
      id: idOf(path, heading.line),
      label: { tag: "data", val: heading.text },
      matches: [],
      expandable: below(all, at).length > 0,
      expanded: true,
      busy: false,
    },
  ];
}

/** Opens the file of a node, at its heading. `editor.open-file` needs no permission while a person waits for the plugin,
 * and the one who pressed Enter in its window does. */
function open(id: string): void {
  const { path, line } = placeOf(id);
  const args: Argument[] = [{ name: "path", value: { tag: "text", val: path } }];
  if (line !== undefined) {
    args.push({ name: "line", value: { tag: "integer", val: line } });
  }
  commands.execute("editor.open-file", args);
}

export default {
  commandHandler: {
    run(command) {
      switch (command) {
        case TOGGLE:
          toolWindows.toggle(TREE);
          return;
        case REFRESH:
          toolWindows.refresh(TREE, undefined);
          return;
        default:
          throw new ApiError({
            code: "acme.headings.unknown-command",
            message: `the plugin has no code for the command ${command}`,
            fix: "handle the command in src/main.ts",
          });
      }
    },
  },
  toolWindowHandler: {
    async treeChildren(_window, parent) {
      if (parent === undefined) {
        return (await files()).map(fileNode);
      }
      const { path, line } = placeOf(parent);
      const all = await headings(path);
      const at = line === undefined ? undefined : all.findIndex((heading) => heading.line === line);
      // The heading is gone since the tree was drawn: nothing is below it.
      return at === -1 ? [] : below(all, at).flatMap((child) => headingNode(path, all, child));
    },
    event(_window, event) {
      if (event.tag === "activated") {
        open(event.val);
      }
    },
  },
  settingsHandler: {
    // The person chose another depth: the core asks for the tree again, what is expanded stays so.
    changed() {
      toolWindows.refresh(TREE, undefined);
    },
  },
  projectHandler: {
    event(event) {
      const changed = event.tag === "files-changed" && event.val.some((change) => change.path.endsWith(".md"));
      if (changed || event.tag === "rescan") {
        toolWindows.refresh(TREE, undefined);
      }
    },
  },
} satisfies Plugin;
