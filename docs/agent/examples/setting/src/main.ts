// Reads the setting when the command runs: its value is a `Value`, `{ tag: "text", val: "World" }` here.
import { notifications, settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.salute.greet") {
        const name = settings.get("author.salute.name");
        const who = name.tag === "text" ? name.val : "World";
        notifications.show("author.salute.hello", [{ name: "who", value: who }]);
      }
    },
  },
} satisfies Plugin;
