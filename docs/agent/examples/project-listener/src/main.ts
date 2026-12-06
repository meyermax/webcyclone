// The core calls `event` of `projectHandler`; `files-changed` comes only to a listener with `file-changes`.
import { statusBar, type Plugin } from "webcyclone:plugin";

export default {
  projectHandler: {
    event(event) {
      if (event.tag === "files-changed" && event.val.length > 0) {
        const last = event.val[event.val.length - 1];
        statusBar.update("author.changes.last", {
          text: { key: "status.changed", arguments: [{ name: "path", value: last.path }] },
          level: "normal",
        });
      }
    },
  },
} satisfies Plugin;
