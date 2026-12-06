// `terminals.run` opens the tab and gives the number of the run; `wait` gives its exit code, `stop` ends it.
import { notifications, terminals, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.tests.run") {
        await terminals.run("Tests", { program: "npm", arguments: ["test"], environment: [] });
        notifications.show("author.tests.started", []);
      }
    },
  },
} satisfies Plugin;
