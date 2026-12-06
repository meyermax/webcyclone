import { notifications, storage, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.tally.count") {
        const count = Number(storage.get("global", "count") ?? "0") + 1;
        storage.set("global", "count", String(count));
        notifications.show("acme.tally.counted", [{ name: "count", value: String(count) }]);
      }
    },
  },
} satisfies Plugin;
