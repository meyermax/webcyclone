// `pickLists.show` with the anchor of the status item; the core asks `items` and runs the command of the choice.
import { pickLists, statusBar, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.mood.pick") {
        pickLists.show("author.mood.list", undefined, { tag: "status-item", val: "author.mood.item" });
      } else if (command === "author.mood.set") {
        const mood = args.find((arg) => arg.name === "mood")?.value;
        statusBar.update("author.mood.item", {
          text: { key: "status.mood", arguments: [{ name: "mood", value: mood?.tag === "text" ? mood.val : "?" }] },
          level: "normal",
          command: "author.mood.pick",
        });
      }
    },
  },
  pickListHandler: {
    items() {
      return ["calm", "busy", "away"].map((mood) => ({
        label: { tag: "data", val: mood },
        pinned: false,
        command: { command: "author.mood.set", arguments: [{ name: "mood", value: { tag: "text", val: mood } }] },
      }));
    },
  },
} satisfies Plugin;
