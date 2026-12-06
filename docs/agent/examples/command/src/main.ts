// The core calls `run` of `commandHandler` with the id of the command a person ran.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.hello.say") {
        notifications.show("author.hello.said", []);
      }
    },
  },
} satisfies Plugin;
