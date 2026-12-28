// The plugin of the tests of permissions (PL-14, docs/decisions/0078). Its tool window answers with what one
// function of the world gave — `ok:<JSON>` — or the code of the error the function threw — `error:<code>`. The
// window is `<function>|<argument>|<argument>`. An argument `own:<…>` is a number the plugin gets first: a
// process it starts, a run in the terminal, a run of a search it was given.
import {
  commands, settings, toolWindows, project, documents, diagnostics, search, statusBar, notifications, background,
  processes, downloads, nativeViews, vcs, pickLists, dialogs, terminals, system, storage, clipboard, secrets,
  leaving, decorations, plugins,
} from "webcyclone:plugin";

const command = (program) => ({ program, arguments: [], environment: [] });
const message = (key) => ({ key, arguments: [] });
const range = { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } };
let lastRun = 0;
const events = [];

async function processNumber(argument) {
  if (argument.startsWith("own:")) return await processes.start(argument.slice(4), command("lint"));
  return Number(argument);
}

async function runNumber(argument) {
  if (argument === "own") return await terminals.run("probe", command("lint"));
  return Number(argument);
}

const calls = {
  "commands.execute": (id) => commands.execute(id, []),
  "settings.get": (key) => settings.get(key),
  "tool-windows.refresh": (window) => toolWindows.refresh(window, undefined),
  "tool-windows.show": (window) => toolWindows.show(window, false),
  "tool-windows.toggle": (window) => toolWindows.toggle(window),
  "tool-windows.select": (window) => toolWindows.select(window, "node"),
  "project.root": () => project.root(),
  "project.read-directory": (path) => project.readDirectory(path).then((entries) => entries.map((e) => e.name).sort()),
  "project.read-times": (path) => project.readTimes(path).then((times) => times.map((e) => e.name).sort()),
  "project.absolute-path": (path) => project.absolutePath(path),
  "project.is-trusted": () => project.isTrusted(),
  "documents.open-documents": () => documents.openDocuments().map((document) => document.path),
  "documents.active": () => documents.active()?.path ?? null,
  "documents.text": (path) => documents.text(path)?.text ?? null,
  "documents.read": (path) => documents.read(path),
  "documents.apply": (path) => documents.apply([{ path, edits: [] }]),
  "documents.save": (path) => documents.save([path]),
  "documents.language-of": (path) => documents.languageOf(path),
  "diagnostics.publish": (provider) => diagnostics.publish(provider, "a.ts", undefined, []),
  "search.add": (run) => search.add(run === "own" ? lastRun : Number(run), []),
  "search.last": () => lastRun,
  "events": () => events.splice(0),
  "status-bar.update": (item) => statusBar.update(item, undefined),
  "status-bar.progress": () => statusBar.progress({ detail: { tag: "data", val: "probe" }, fraction: 0.5, stoppable: false }),
  "notifications.show": (id) => notifications.show(id, []),
  "notifications.hide": (id) => notifications.hide(id),
  "background.start": (task) => background.start(task),
  "background.sleep": () => background.sleep(1),
  "background.finish-before-leaving": (task) => background.finishBeforeLeaving(task, undefined),
  "background.take-turn": (task) => background.takeTurn(task),
  "background.end-turn": (task) => background.endTurn(task),
  "background.want-turn": (task) => background.wantTurn(task),
  "processes.start": (process, program) => processes.start(process, command(program)).then(() => "started"),
  "processes.write": async (n) => processes.write(await processNumber(n), [120]),
  "processes.close-input": async (n) => processes.closeInput(await processNumber(n)),
  "processes.read": async (n) => {
    const number = await processNumber(n);
    processes.kill(number);
    return processes.read(number).then(() => "read");
  },
  "processes.kill": async (n) => processes.kill(await processNumber(n)),
  "processes.finish-before-leaving": async (n) => processes.finishBeforeLeaving(await processNumber(n), message("name")),
  "processes.resize": async (n) => processes.resize(await processNumber(n), { columns: 80, rows: 24 }),
  "processes.foreground": async (n) => processes.foreground(await processNumber(n)) ?? null,
  "downloads.fetch": (download) => downloads.fetch(download),
  "downloads.find": (download) => downloads.find(download),
  "native-views.open": (view) => nativeViews.open(view, "key", false),
  "native-views.close": (view) => nativeViews.close(view, "key"),
  "vcs.set-statuses": (provider) => vcs.setStatuses(provider, []),
  "vcs.bases-changed": (provider) => vcs.basesChanged(provider, undefined),
  "vcs.watch": (provider) => vcs.watch(provider, []),
  "pick-lists.show": (list) => pickLists.show(list, undefined, { tag: "center" }),
  "dialogs.ask-text": (prompt) => dialogs.askText(prompt, "", undefined, []),
  "dialogs.confirm": (confirmation) => dialogs.confirm(confirmation, [], []),
  "terminals.run": (program) => terminals.run("probe", command(program)).then(() => "ran"),
  // A run that the terminal does not end: what the service is doing after the check, not its end.
  "terminals.wait": async (run) => {
    const waited = terminals.wait(await runNumber(run)).then(() => "waited");
    return Promise.race([waited, background.sleep(200).then(() => "waiting")]);
  },
  "terminals.stop": async (run) => terminals.stop(await runNumber(run)),
  "terminals.ended": (provider) => terminals.ended(provider, 1, undefined),
  "system.open-url": (url) => system.openUrl(url),
  "storage.get": (key) => storage.get("global", key) ?? null,
  "storage.keys": (prefix) => storage.keys("global", prefix),
  "storage.set": (key, value) => storage.set("global", key, value),
  "storage.flush": () => storage.flush("global"),
  "clipboard.read-text": () => clipboard.readText(),
  "clipboard.write-text": (text) => clipboard.writeText(text),
  "secrets.get": (name) => secrets.get(name),
  "secrets.set": (name, value) => secrets.set(name, value),
  "secrets.delete": (name) => secrets.delete(name),
  "leaving.mark": (key) => leaving.mark(key ? message(key) : undefined),
  "decorations.set": (source) => decorations.set(source, "a.ts", undefined, [{ range, kind: { tag: "strikethrough" } }]),
  // What a person does to plugins (docs/decisions/0081): never a third-party plugin.
  "plugins.all": () => plugins.all(),
  "plugins.console": (plugin) => plugins.console(plugin, 10),
  "plugins.changed": () => plugins.changed(0),
  "plugins.reload": (plugin) => plugins.reload(plugin),
  "plugins.set-enabled": (plugin) => plugins.setEnabled(plugin, false),
  "plugins.freeze": (plugin) => plugins.freeze(plugin),
  "plugins.unfreeze": (plugin) => plugins.unfreeze(plugin),
  "plugins.show-folder": (plugin) => plugins.showFolder(plugin),
  "plugins.start-recording": (plugin) => plugins.startRecording(plugin),
  "plugins.stop-recording": (plugin) => plugins.stopRecording(plugin),
  "plugins.agent-session": (plugin) => plugins.agentSession(plugin, "claude", []),
};

export default {
  toolWindowHandler: {
    async text(window) {
      const [name, ...args] = window.split("|");
      const call = calls[name];
      if (!call) return `unknown:${name}`;
      try {
        const answer = await call(...args);
        return `ok:${JSON.stringify(answer ?? null)}`;
      } catch (error) {
        return `error:${error.code ?? String(error)}`;
      }
    },
  },
  searchHandler: {
    async search(source, query) {
      lastRun = query.run;
      // Stays running until the test cancels it: the run is the plugin's.
      await new Promise(() => {});
    },
  },
  commandHandler: {
    async run() {},
  },
  documentHandler: {
    event(event) {
      const path = event.val?.path ?? event.val ?? "";
      events.push(`${event.tag} ${path}`);
    },
  },
  projectHandler: {
    event(event) {
      const paths = event.tag === "files-changed" ? event.val.map((change) => change.path) : event.val;
      events.push(`${event.tag} ${JSON.stringify(paths)}`);
    },
  },
  languageHandler: {
    codeActions(provider, document) {
      return [{ title: `fix ${document.path}`, kind: "quick-fix", preferred: true, data: document.path }];
    },
    resolveCodeAction(provider, document, data) {
      return [{ path: data === "outside" ? "/etc/hosts" : document.path, edits: [] }];
    },
  },
};
