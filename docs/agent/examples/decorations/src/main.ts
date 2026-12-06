// `decorations.set` replaces what the source set for a file; the ranges move with the edits after its version.
import { decorations, documents, type Decoration, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command !== "author.underline.mark") {
        return;
      }
      for (const document of documents.openDocuments()) {
        const text = documents.text(document.path);
        if (text === undefined) {
          continue;
        }
        const found: Decoration[] = [];
        text.text.split("\n").forEach((line, index) => {
          for (let at = line.indexOf("FIXME"); at >= 0; at = line.indexOf("FIXME", at + 5)) {
            const range = { start: { line: index, character: at }, end: { line: index, character: at + 5 } };
            found.push({ range, kind: { tag: "underline", val: { wavy: true, color: "warning" } } });
            found.push({ range, kind: { tag: "ruler", val: "warning" } });
          }
        });
        decorations.set("author.underline.fixme", document.path, text.version, found);
      }
    },
  },
} satisfies Plugin;
