// `event` hears each event of a document of the languages of the listener, one at a time; it has 50 ms, so it only
// reads the text from memory.
import { documents, statusBar, type Plugin } from "webcyclone:plugin";

function count(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const words = text.text.split(/\s+/).filter((word) => word.length > 0).length;
  statusBar.update("author.words.count", {
    text: { key: "status.words", arguments: [{ name: "count", value: String(words) }] },
    level: "normal",
  });
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        count(event.val.path);
      } else if (event.tag === "changed") {
        count(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        const last = open.at(-1);
        if (last !== undefined) {
          count(last.path);
        }
      }
    },
  },
} satisfies Plugin;
