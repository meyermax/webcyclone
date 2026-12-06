// The keys run the command as Find Action does: `run` gets its id.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.keys.hello") {
        notifications.show("author.keys.said", []);
      }
    },
  },
} satisfies Plugin;
