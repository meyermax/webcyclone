// `show` shows a notification of the plugin with its arguments; `hide` takes it away.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.reminder.remind") {
        notifications.show("author.reminder.water", []);
      } else if (command === "author.reminder.dismiss") {
        notifications.hide("author.reminder.water");
      }
    },
  },
} satisfies Plugin;
