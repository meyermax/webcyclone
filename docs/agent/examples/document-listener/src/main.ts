// The core calls `event` of `documentHandler` for every event of a document of the languages of the listener.
import { documents, statusBar, type Plugin } from "webcyclone:plugin";

function show(path: string) {
  statusBar.update("author.opened.last", {
    text: { key: "status.opened", arguments: [{ name: "path", value: path }] },
    level: "normal",
  });
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        show(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        const last = open.at(-1);
        if (last !== undefined) {
          show(last.path);
        }
      }
    },
  },
} satisfies Plugin;
