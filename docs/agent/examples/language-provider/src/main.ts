// On each opened or changed document: look at its text, publish the warnings as the provider.
import { diagnostics, documents, type Diagnostic, type Plugin } from "webcyclone:plugin";

function check(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const found: Diagnostic[] = [];
  text.text.split("\n").forEach((line, index) => {
    const at = line.indexOf("TODO");
    if (at >= 0) {
      found.push({
        range: { start: { line: index, character: at }, end: { line: index, character: at + 4 } },
        severity: "warning",
        message: "Something is left to do",
        source: "todos",
        tags: [],
        related: [],
      });
    }
  });
  diagnostics.publish("author.todos.checks", path, text.version, found);
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        check(event.val.path);
      } else if (event.tag === "changed") {
        check(event.val.path);
      }
    },
  },
} satisfies Plugin;
