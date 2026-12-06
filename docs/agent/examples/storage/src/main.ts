// `storage.get` and `set` work in memory at once; the core writes the store later. Values are text.
import { notifications, storage, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.visits.count") {
        const count = Number(storage.get("global", "visits") ?? "0") + 1;
        storage.set("global", "visits", String(count));
        notifications.show("author.visits.said", [{ name: "count", value: String(count) }]);
      }
    },
  },
} satisfies Plugin;
