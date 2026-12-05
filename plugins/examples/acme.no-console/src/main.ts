// Example 3: a diagnostic with a quick fix (PL-7, PL-8). A call of `console.log` in an open TypeScript or JavaScript
// file is a warning, or an error as the setting says, with an icon on the margin. Alt+Enter on a call that is alone
// on its line offers "Remove console.log": the core applies the removal as one transaction, one step of undo; a click
// on the icon does the same.
import {
  ApiError,
  decorations,
  diagnostics,
  documents,
  settings,
  type CodeAction,
  type Decoration,
  type Diagnostic,
  type DocumentEdits,
  type Plugin,
  type Severity,
} from "webcyclone:plugin";
import { callsIn, type Call } from "./calls.ts";

const CHECKS = "acme.no-console.checks";
const MARKS = "acme.no-console.marks";
const REMOVE = "acme.no-console.remove";
const SEVERITY = "acme.no-console.severity";
const LANGUAGES = new Set(["typescript", "typescriptreact", "javascript", "javascriptreact"]);
// A language provider gives its texts as they are, in its own language: the API has no keys for them.
const MESSAGE = "console.log is left in the code";
const FIX = "Remove console.log";

function severity(): Severity {
  const value = settings.get(SEVERITY);
  return value.tag === "text" && value.val === "error" ? "error" : "warning";
}

/** The icon of a call on the margin; a click on it removes a call that is alone on its line. */
function icon(path: string, call: Call, level: Severity): Decoration {
  const line = call.range.start.line;
  return {
    range: call.range,
    kind: {
      tag: "gutter-icon",
      val: {
        icon: { tag: "severity", val: level },
        tooltip: { key: call.alone ? "marks.remove" : "marks.left", arguments: [] },
        command: call.alone
          ? {
              command: REMOVE,
              arguments: [
                { name: "path", value: { tag: "text", val: path } },
                { name: "line", value: { tag: "integer", val: line } },
              ],
            }
          : undefined,
      },
    },
  };
}

/** Publishes what the rule finds in an open document, for the version of the text it read. */
function check(path: string): void {
  const text = documents.text(path);
  if (text === undefined) {
    return; // closed meanwhile
  }
  const calls = callsIn(text.text);
  const level = severity();
  const found = calls.map(
    (call): Diagnostic => ({ range: call.range, severity: level, message: MESSAGE, code: "no-console", tags: [], related: [] }),
  );
  diagnostics.publish(CHECKS, path, text.version, found);
  decorations.set(MARKS, path, text.version, calls.map((call) => icon(path, call, level)));
}

function checkOpenDocuments(): void {
  for (const document of documents.openDocuments()) {
    if (LANGUAGES.has(document.language)) {
      check(document.path);
    }
  }
}

/** The edit that removes the line of a call, for the text of the document now. */
function removal(path: string, line: number): DocumentEdits {
  const text = documents.text(path);
  const lines = text?.text.split(/\r\n|\r|\n/) ?? [];
  const call = text === undefined ? undefined : callsIn(text.text).find((call) => call.range.start.line === line);
  if (text === undefined || call === undefined || !call.alone) {
    throw new ApiError({
      code: "acme.no-console.moved",
      message: `line ${line + 1} of ${path} is not a call of console.log alone any more`,
      fix: "press Alt+Enter on the call again",
    });
  }
  // The line and its line break; the last line takes the break before it.
  const last = line === lines.length - 1;
  const start = last && line > 0 ? { line: line - 1, character: (lines[line - 1] ?? "").length } : { line, character: 0 };
  const end = last ? { line, character: (lines[line] ?? "").length } : { line: line + 1, character: 0 };
  return { path, version: text.version, edits: [{ range: { start, end }, newText: "" }] };
}

export default {
  documentHandler: {
    event(event) {
      switch (event.tag) {
        case "opened":
          check(event.val.path);
          return;
        case "changed":
          check(event.val.path);
          return;
        case "closed":
          diagnostics.publish(CHECKS, event.val, undefined, []);
          decorations.set(MARKS, event.val, undefined, []);
          return;
        case "lost":
          checkOpenDocuments();
          return;
        case "saved":
        case "indentation-changed":
        case "selection-changed":
          return;
      }
    },
  },
  languageHandler: {
    codeActions(_provider, document, range, kind) {
      if (kind !== undefined && kind !== "quick-fix") {
        return [];
      }
      const text = documents.text(document.path);
      const calls = text === undefined ? [] : callsIn(text.text);
      const lines = calls.filter((call) => call.alone).map((call) => call.range.start.line);
      return lines
        .filter((line) => line >= range.start.line && line <= range.end.line)
        .map((line): CodeAction => ({ title: FIX, kind: "quick-fix", preferred: true, data: String(line) }));
    },
    resolveCodeAction(_provider, document, data) {
      // The core applies the edits: one transaction, one step of undo (PL-7).
      return [removal(document.path, Number(data))];
    },
  },
  commandHandler: {
    async run(command, args) {
      if (command !== REMOVE) {
        throw new ApiError({
          code: "acme.no-console.unknown-command",
          message: `the plugin has no code for the command ${command}`,
          fix: "handle the command in src/main.ts",
        });
      }
      const path = args.find((arg) => arg.name === "path")?.value;
      const line = args.find((arg) => arg.name === "line")?.value;
      if (path?.tag !== "text" || line?.tag !== "integer") {
        return; // the core checked the arguments against the parameters of plugin.toml
      }
      // One step of undo too. An error of the service (the file changed meanwhile, it may not be written) ends
      // the command, and the window shows it.
      await documents.apply([removal(path.val, line.val)]);
    },
  },
  settingsHandler: {
    changed(key) {
      if (key === SEVERITY) {
        checkOpenDocuments();
      }
    },
  },
} satisfies Plugin;
