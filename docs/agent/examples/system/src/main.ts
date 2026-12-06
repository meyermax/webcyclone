// `system.openUrl` ends when the system has taken the link.
import { system, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.docs-link.open") {
        await system.openUrl("https://example.com/docs");
      }
    },
  },
} satisfies Plugin;
