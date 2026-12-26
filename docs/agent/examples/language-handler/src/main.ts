// The listener publishes the warnings; `codeActions` offers a fix for a range, `resolveCodeAction` gives its edits
// for the `data` the action had.
import { diagnostics, documents, type Diagnostic, type Plugin, type Range } from "webcyclone:plugin";

const PROVIDER = "author.spelling.checks";

function typos(text: string): Range[] {
  const found: Range[] = [];
  text.split("\n").forEach((line, index) => {
    for (let at = line.indexOf("teh"); at >= 0; at = line.indexOf("teh", at + 3)) {
      found.push({ start: { line: index, character: at }, end: { line: index, character: at + 3 } });
    }
  });
  return found;
}

function check(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const found: Diagnostic[] = typos(text.text).map((range) => ({
    range,
    severity: "warning",
    message: "Did you mean 'the'?",
    tags: [],
    related: [],
  }));
  diagnostics.publish(PROVIDER, path, text.version, found);
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        check(event.val.path);
      } else if (event.tag === "changed") {
        check(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        open.forEach((document) => check(document.path));
      }
    },
  },
  languageHandler: {
    codeActions(provider, document, range) {
      const text = documents.text(document.path);
      if (text === undefined || text.version !== document.version) {
        return [];
      }
      const typo = typos(text.text).find((found) => found.start.line === range.start.line);
      if (typo === undefined) {
        return [];
      }
      return [{ title: "Replace with 'the'", kind: "quick-fix", preferred: true, data: JSON.stringify(typo) }];
    },
    resolveCodeAction(provider, document, data) {
      const range: Range = JSON.parse(data);
      return [{ path: document.path, version: document.version, edits: [{ range, newText: "the" }] }];
    },
  },
} satisfies Plugin;
