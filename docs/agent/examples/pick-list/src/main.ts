// The command shows the list; the core asks `items` of `pickListHandler` and runs the command of the chosen item.
import { notifications, pickLists, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.colors.pick") {
        pickLists.show("author.colors.list", undefined, { tag: "center" });
      } else if (command === "author.colors.chosen") {
        const color = args.find((arg) => arg.name === "color")?.value;
        const name = color?.tag === "text" ? color.val : "?";
        notifications.show("author.colors.picked", [{ name: "color", value: name }]);
      }
    },
  },
  pickListHandler: {
    items() {
      return ["red", "green", "blue"].map((color) => ({
        label: { tag: "data", val: color },
        pinned: false,
        command: {
          command: "author.colors.chosen",
          arguments: [{ name: "color", value: { tag: "text", val: color } }],
        },
      }));
    },
  },
} satisfies Plugin;
