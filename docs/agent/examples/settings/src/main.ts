// `settings.get` gives the current value of a setting of the plugin or of the core, as a `Value` of its kind.
import { notifications, settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.margin.show") {
        const columns = settings.get("author.margin.columns");
        const shown = columns.tag === "integer" ? String(columns.val) : "?";
        notifications.show("author.margin.said", [{ name: "columns", value: shown }]);
      }
    },
  },
} satisfies Plugin;
