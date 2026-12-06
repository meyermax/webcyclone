// `statusBar.update` replaces what the item shows; `undefined` hides it.
import { statusBar, type Plugin } from "webcyclone:plugin";

let working = false;

export default {
  commandHandler: {
    run(command) {
      if (command === "author.busy.toggle") {
        working = !working;
        statusBar.update("author.busy.state", {
          text: { key: working ? "status.working" : "status.idle", arguments: [] },
          level: working ? "busy" : "normal",
          command: "author.busy.toggle",
        });
      }
    },
  },
} satisfies Plugin;
