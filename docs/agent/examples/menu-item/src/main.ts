// The item runs the command: `run` gets its id.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.menu.hello") {
        notifications.show("author.menu.said", []);
      }
    },
  },
} satisfies Plugin;
