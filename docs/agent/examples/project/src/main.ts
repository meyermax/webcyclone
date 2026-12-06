// `root` is the absolute path of the project; `isTrusted` whether a person trusts it.
import { notifications, project, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.where.show") {
        const root = await project.root();
        const name = root.split("/").pop() ?? root;
        const trust = project.isTrusted() ? "trusted" : "not trusted";
        notifications.show("author.where.said", [
          { name: "name", value: name },
          { name: "trust", value: trust },
        ]);
      }
    },
  },
} satisfies Plugin;
