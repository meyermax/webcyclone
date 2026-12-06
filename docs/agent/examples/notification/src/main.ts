// Shows the notification with the value of its argument `who`.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.greeting.greet") {
        notifications.show("author.greeting.hello", [{ name: "who", value: "World" }]);
      }
    },
  },
} satisfies Plugin;
