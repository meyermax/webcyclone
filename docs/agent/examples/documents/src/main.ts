// `openDocuments` and `active` answer at once from memory; `text` gives the current text of an open document,
// `read` the text of any file the plugin may read.
import { documents, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.open-files.count") {
        const open = documents.openDocuments();
        const active = documents.active()?.path ?? "none";
        notifications.show("author.open-files.said", [
          { name: "count", value: String(open.length) },
          { name: "active", value: active },
        ]);
      }
    },
  },
} satisfies Plugin;
