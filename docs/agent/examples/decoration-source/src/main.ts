// On each opened or changed document: the decorations of its lines, set for its version.
import { decorations, documents, type Decoration, type Plugin } from "webcyclone:plugin";

function mark(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const found: Decoration[] = [];
  text.text.split("\n").forEach((line, index) => {
    if (line.startsWith("NOTE")) {
      const range = { start: { line: index, character: 0 }, end: { line: index, character: line.length } };
      found.push({ range, kind: { tag: "background", val: "info" } });
      found.push({
        range,
        kind: { tag: "gutter-icon", val: { icon: { tag: "severity", val: "information" }, tooltip: { key: "marks.note", arguments: [] } } },
      });
    }
  });
  decorations.set("author.notes-marks.notes", path, text.version, found);
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        mark(event.val.path);
      } else if (event.tag === "changed") {
        mark(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        open.forEach((document) => mark(document.path));
      }
    },
  },
} satisfies Plugin;
