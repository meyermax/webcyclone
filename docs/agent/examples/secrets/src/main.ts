// `secrets.set`, `get` and `delete` reach only the plugin's own secrets; the system may ask the person, so they may
// take seconds.
import { notifications, secrets, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.token.remember") {
        await secrets.set("token", "t0k3n");
      } else if (command === "author.token.check") {
        const token = await secrets.get("token");
        notifications.show(token === undefined ? "author.token.none" : "author.token.kept", []);
      }
    },
  },
} satisfies Plugin;
