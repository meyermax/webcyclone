// The core calls `event` of `documentHandler` for every event of a document of the languages of the listener.
import { statusBar, type Plugin } from "webcyclone:plugin";

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        statusBar.update("author.opened.last", {
          text: { key: "status.opened", arguments: [{ name: "path", value: event.val.path }] },
          level: "normal",
        });
      }
    },
  },
} satisfies Plugin;
