// The code of the plugin of the tests, see plugin.toml.
import {
  ApiError,
  commands,
  dialogs,
  documents,
  notifications,
  pickLists,
  processes,
  project,
  statusBar,
  storage,
  toolWindows,
  type Argument,
  type MessageArgument,
  type Plugin,
  type TreeNode,
} from "webcyclone:plugin";

/** The tests write a folder of theirs here and in plugin.toml. */
const HOME = "~";
/** A place in the home directory as the system writes it; an error when a person did not allow it. */
const atHome = (path: string): string => project.absolutePath(`${HOME}/${path}`);
const FILES = "acme.remote.files";
/** Never the `ssh` of the person, see plugin.toml. */
const SSH = "acme-ssh";
const ID = "acme.remote.";

/** The hosts, the running connection of each, the copies on this machine and what each is a copy of. */
const hosts = new Set<string>();
const connections = new Map<string, number>();
const copies = new Map<string, { host: string; path: string }>();
/** The folders where the plugin put something: they open, so that the person sees it. */
const opened = new Set<string>();
let looked = false;

const said = (error: unknown): string => (error instanceof ApiError ? `${error.message} (${error.code})` : String(error));
const words = (values: Record<string, string>): MessageArgument[] =>
  Object.entries(values).map(([name, value]) => ({ name, value }));
const quoted = (path: string): string => `'${path.replaceAll("'", "'\\''")}'`;
const named = (args: readonly Argument[], name: string): string | undefined => {
  const value = args.find((it) => it.name === name)?.value;
  return value?.tag === "text" ? value.val : undefined;
};
const later = (command: string, name: string, val: string): void =>
  commands.execute(ID + command, [{ name, value: { tag: "text", val } }]);

/** `host:path` of a node; the host alone has no path. */
function placeOf(id: string): { host: string; path: string } {
  const colon = id.indexOf(":");
  return colon < 0 ? { host: id, path: "." } : { host: id.slice(0, colon), path: id.slice(colon + 1) };
}

/** Runs a program to its end and gives what it wrote. */
async function run(process: string, program: string, args: string[], input?: string): Promise<string> {
  const id = await processes.start(process, { program, arguments: args, environment: [] });
  if (input !== undefined) {
    processes.write(id, new TextEncoder().encode(input));
  }
  processes.closeInput(id);
  const wrote = { standard: "", error: "" };
  // A letter may be cut between two parts.
  const letters = { standard: new TextDecoder(), error: new TextDecoder() };
  for (;;) {
    const part = await processes.read(id);
    if (part.tag !== "exited") {
      wrote[part.tag] += letters[part.tag].decode(part.val, { stream: true });
      continue;
    }
    if (part.val !== 0) {
      throw new ApiError({
        code: "acme.remote.failed",
        message: wrote.error.trim() || `${program} ended with ${part.val}`,
        fix: "look at the host and at its address in the configuration of ssh",
      });
    }
    return wrote.standard;
  }
}

const remote = (host: string, command: string, input?: string): Promise<string> =>
  run("acme.remote.ssh", SSH, [host, command], input);

/** The hosts of the configuration of ssh and the ones the person added. A file that is not there names none. */
async function lookForHosts(): Promise<void> {
  looked = true;
  const files = [".ssh/config", ".ssh/acme-hosts"];
  try {
    const more = await project.readDirectory(atHome(".ssh/configs"));
    files.push(...more.filter((it) => it.kind === "file").map((it) => `.ssh/configs/${it.name}`));
  } catch {
    // There is no such folder.
  }
  for (const file of files) {
    try {
      for (const [, host] of (await documents.read(atHome(file))).matchAll(/^\s*Host\s+([^\s*?]+)\s*$/gim)) {
        hosts.add(host ?? "");
      }
    } catch {
      // Nor such a file.
    }
  }
  for (const host of JSON.parse(storage.get("global", "hosts") ?? "[]") as string[]) {
    hosts.add(host);
  }
  if (hosts.size === 0) {
    notifications.show("acme.remote.nowhere", []);
  }
}

/** A program that stays as long as the connection does. */
async function connect(host: string): Promise<void> {
  if (connections.has(host)) {
    return;
  }
  await remote(host, "true");
  const id = await processes.start("acme.remote.ssh", { program: SSH, arguments: [host, "cat"], environment: [] });
  connections.set(host, id);
  notifications.show("acme.remote.connected", words({ host }));
  show(host);
}

function show(host: string | undefined): void {
  statusBar.update("acme.remote.state", {
    text: host === undefined ? { key: "status.none", arguments: [] } : { key: "status.connected", arguments: words({ host }) },
    tooltip: { key: "status.tooltip", arguments: [] },
    level: "normal",
    command: "acme.remote.choose",
  });
}

/** The program of a connection is gone, and nobody asked the plugin to end it: the server went, or a person took back. */
function lost(program: number): void {
  for (const [host, id] of connections) {
    if (id === program) {
      connections.delete(host);
      notifications.show("acme.remote.lost", words({ host }));
      show(undefined);
    }
  }
}

async function level(id: string): Promise<TreeNode[]> {
  const { host, path } = placeOf(id);
  try {
    await connect(host);
    const listed = await remote(host, `ls -1Ap -- ${quoted(path)}`);
    return listed.split("\n").filter((it) => it !== "").map((entry) => {
      const folder = entry.endsWith("/");
      const name = folder ? entry.slice(0, -1) : entry;
      return {
        id: `${host}:${path === "." ? "" : `${path}/`}${name}`,
        label: { tag: "data", val: name },
        matches: [],
        icon: folder ? { tag: "directory" } : { tag: "file", val: name },
        expandable: folder,
        expanded: opened.has(`${host}:${path === "." ? "" : `${path}/`}${name}`),
        busy: false,
      };
    });
  } catch (error) {
    notifications.show("acme.remote.failed", words({ host, reason: said(error) }));
    throw error;
  }
}

/** Opens a file of the server: its copy on this machine is what the editor shows. */
async function open(id: string): Promise<void> {
  const { host, path } = placeOf(id);
  const local = atHome(`.cache/acme-remote/${host}/${path}`);
  const text = await remote(host, `cat -- ${quoted(path)}`);
  await run("acme.remote.copy", "mkdir", ["-p", local.slice(0, local.lastIndexOf("/"))]);
  await run("acme.remote.copy", "dd", [`of=${local}`, "status=none"], text);
  copies.set(local, { host, path });
  storage.set("project", `copy:${local}`, JSON.stringify({ host, path }));
  commands.execute("editor.open-file", [{ name: "path", value: { tag: "text", val: local } }]);
}

async function send(local: string): Promise<void> {
  const copy = copies.get(local);
  if (copy === undefined) {
    return;
  }
  const file = copy.path.slice(copy.path.lastIndexOf("/") + 1);
  try {
    await remote(copy.host, `cat > ${quoted(copy.path)}`, documents.text(local)?.text ?? (await documents.read(local)));
    notifications.show("acme.remote.sent", words({ file, host: copy.host }));
  } catch (error) {
    notifications.show("acme.remote.unsent", words({ file, host: copy.host, reason: said(error) }));
  }
}

// Woken, it knows the copies of the last run that are open.
for (const document of documents.openDocuments()) {
  const kept = storage.get("project", `copy:${document.path}`);
  if (kept !== undefined) {
    copies.set(document.path, JSON.parse(kept));
  }
}

export default {
  commandHandler: {
    async run(command, args) {
      const element = named(args, "element");
      const text = named(args, "text") ?? "";
      switch (command.slice(ID.length)) {
        case "toggle":
          toolWindows.toggle(FILES);
          return;
        case "add":
          dialogs.askText("acme.remote.host", "", undefined, []);
          return;
        case "added":
          hosts.add(text);
          storage.set("global", "hosts", JSON.stringify([...hosts]));
          toolWindows.show(FILES, true);
          toolWindows.refresh(FILES, undefined);
          toolWindows.select(FILES, text);
          return;
        case "choose":
          pickLists.show("acme.remote.hosts", undefined, { tag: "status-item", val: "acme.remote.state" });
          return;
        case "chosen":
          await connect(named(args, "host") ?? "");
          toolWindows.show(FILES, true);
          return;
        case "refresh":
          toolWindows.refresh(FILES, undefined);
          return;
        case "open":
          if (element !== undefined) {
            await open(element);
          }
          return;
        case "create":
          if (element !== undefined) {
            const { host, path } = placeOf(element);
            const folder = path === "." ? host : element;
            dialogs.askText("acme.remote.name", "", undefined, [{ name: "folder", value: { tag: "text", val: folder } }]);
          }
          return;
        case "named": {
          const folder = named(args, "folder") ?? "";
          const { host, path } = placeOf(folder);
          const made = path === "." ? text : `${path}/${text}`;
          await remote(host, `: > ${quoted(made)}`);
          opened.add(folder);
          toolWindows.refresh(FILES, undefined);
          toolWindows.select(FILES, `${host}:${made}`);
          return;
        }
        case "send":
          await send(named(args, "path") ?? "");
          return;
        case "disconnect":
          for (const [host, id] of connections) {
            if (element === undefined || placeOf(element).host === host) {
              connections.delete(host);
              processes.kill(id);
            }
          }
          show(undefined);
          return;
        case "terminal":
          commands.execute("terminal.new-tab", []);
          return;
      }
    },
  },
  toolWindowHandler: {
    async treeChildren(_window, parent): Promise<TreeNode[]> {
      if (parent !== undefined) {
        return level(parent);
      }
      if (!looked) {
        await lookForHosts();
      }
      return [...hosts].sort().map((host) => ({
        id: host,
        label: { tag: "data", val: host },
        matches: [],
        icon: { tag: "action", val: "package" },
        expandable: true,
        expanded: opened.has(host),
        busy: false,
      }));
    },
    event(_window, event) {
      // A double click on a file; an event has 50 ms, a command has the time.
      if (event.tag === "activated" && event.val.includes(":")) {
        later("open", "element", event.val);
      }
    },
  },
  pickListHandler: {
    async items() {
      if (!looked) {
        await lookForHosts();
      }
      return [...hosts].sort().map((host) => ({
        label: { tag: "data", val: host },
        pinned: false,
        command: { command: "acme.remote.chosen", arguments: [{ name: "host", value: { tag: "text", val: host } }] },
      }));
    },
  },
  projectHandler: {
    event(event) {
      if (event.tag === "program-ended" && event.val.program.tag === "process") {
        lost(event.val.program.val);
      }
    },
  },
  documentHandler: {
    event(event) {
      if (event.tag === "saved" && copies.has(event.val.path)) {
        later("send", "path", event.val.path);
      }
    },
  },
} satisfies Plugin;
