// `dialogs.confirm` shows the question while the person waits for the command; only its button runs the command of
// the confirmation.
import { dialogs, notifications, type Plugin } from "webcyclone:plugin";

let clicks = 3;

export default {
  commandHandler: {
    run(command) {
      if (command === "author.reset.start") {
        dialogs.confirm("author.reset.ask", [{ name: "count", value: String(clicks) }], []);
      } else if (command === "author.reset.confirmed") {
        clicks = 0;
        notifications.show("author.reset.done", []);
      }
    },
  },
} satisfies Plugin;
