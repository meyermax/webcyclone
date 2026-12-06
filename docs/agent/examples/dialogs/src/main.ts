// `dialogs.askText` shows the prompt and returns at once; the answer comes as the command of the prompt. Asked from
// that command, it shows the prompt again with an error.
import { dialogs, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.new-note.create") {
        dialogs.askText("author.new-note.title", "", undefined, []);
      } else if (command === "author.new-note.answer") {
        const text = args.find((arg) => arg.name === "text")?.value;
        const title = text?.tag === "text" ? text.val.trim() : "";
        if (title === "") {
          dialogs.askText("author.new-note.title", "", { key: "prompts.empty", arguments: [] }, []);
        } else {
          notifications.show("author.new-note.created", [{ name: "title", value: title }]);
        }
      }
    },
  },
} satisfies Plugin;
