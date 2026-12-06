// `publish` replaces what the provider said of a file; the ranges belong to the version of the text they were found in.
import { diagnostics, documents, type Diagnostic, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command !== "author.long-lines.check") {
        return;
      }
      for (const document of documents.openDocuments()) {
        const text = documents.text(document.path);
        if (text === undefined) {
          continue;
        }
        const found: Diagnostic[] = [];
        text.text.split("\n").forEach((line, index) => {
          if (line.length > 80) {
            found.push({
              range: { start: { line: index, character: 80 }, end: { line: index, character: line.length } },
              severity: "warning",
              message: `The line is ${line.length} characters long`,
              tags: [],
              related: [],
            });
          }
        });
        diagnostics.publish("author.long-lines.checks", document.path, text.version, found);
      }
    },
  },
} satisfies Plugin;
