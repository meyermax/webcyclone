// The top level runs when the plugin is loaded; `changed` of `settingsHandler` is the event of a change after it.
import { settings, statusBar, type Plugin, type Value } from "webcyclone:plugin";

function show(value: Value) {
  const mode = value.tag === "text" ? value.val : "?";
  statusBar.update("author.speed.state", {
    text: { key: "status.speed", arguments: [{ name: "mode", value: mode }] },
    level: "normal",
  });
}

show(settings.get("author.speed.mode"));

export default {
  settingsHandler: {
    changed(key, value) {
      if (key === "author.speed.mode") {
        show(value);
      }
    },
  },
  commandHandler: {
    run() {
      // Loading the code is all it does: the top level shows the setting.
    },
  },
} satisfies Plugin;
