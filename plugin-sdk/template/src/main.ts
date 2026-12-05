// The code of the plugin: the handlers its contributions need, exported by default. It runs when one of them is
// needed first, such as when its command runs; an edit of this file is the plugin's new behaviour at once.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.my-plugin.hello") {
        notifications.show("author.my-plugin.said", []);
      }
    },
  },
} satisfies Plugin;
