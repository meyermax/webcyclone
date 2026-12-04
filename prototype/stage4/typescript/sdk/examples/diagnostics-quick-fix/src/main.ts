// Diagnostics with a quick fix: every `console.log(` is a warning; the fix deletes its line.
import { diagnostics, documents, type CodeAction, type Diagnostic, type Plugin, type Range } from "webcyclone:plugin";

const PROVIDER = "acme.no-console.provider";
const CALL = "console.log(";

function check(path: string): void {
  const current = documents.text(path);
  if (current === undefined) {
    return;
  }
  const found: Diagnostic[] = [];
  current.text.split("\n").forEach((line, index) => {
    const at = line.indexOf(CALL);
    if (at >= 0) {
      found.push({
        range: { start: { line: index, character: at }, end: { line: index, character: at + CALL.length - 1 } },
        severity: "warning",
        message: "console.log is left in the code",
        code: "no-console",
        source: "acme",
        tags: [],
        related: [],
      });
    }
  });
  diagnostics.publish(PROVIDER, path, current.version, found);
}

export default {
  documentHandler: {
    async event(event) {
      switch (event.tag) {
        case "opened":
        case "saved":
          check(event.val.path);
          break;
        case "changed":
          check(event.val.path);
          break;
        case "closed":
          diagnostics.publish(PROVIDER, event.val, undefined, []);
          break;
        case "indentation-changed":
        case "lost":
          break;
      }
    },
  },
  languageHandler: {
    async codeActions(_provider, document, range, _kind): Promise<CodeAction[]> {
      const line = documents.text(document.path)?.text.split("\n")[range.start.line] ?? "";
      if (!line.includes(CALL)) {
        return [];
      }
      return [{ title: "Delete the line with console.log", kind: "quick-fix", preferred: true, data: String(range.start.line) }];
    },
    async resolveCodeAction(_provider, document, data) {
      const line = Number(data);
      const whole: Range = { start: { line, character: 0 }, end: { line: line + 1, character: 0 } };
      return [{ path: document.path, version: document.version, edits: [{ range: whole, newText: "" }] }];
    },
  },
} satisfies Plugin;
