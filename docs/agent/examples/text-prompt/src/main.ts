// `dialogs.askText` shows the prompt while the person waits for the command; the answer is the argument `text` of
// the command of the prompt.
import { dialogs, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.ask.start") {
        dialogs.askText("author.ask.name", "", undefined, []);
      } else if (command === "author.ask.answer") {
        const text = args.find((arg) => arg.name === "text")?.value;
        const name = text?.tag === "text" ? text.val : "";
        notifications.show("author.ask.met", [{ name: "name", value: name }]);
      }
    },
  },
} satisfies Plugin;
