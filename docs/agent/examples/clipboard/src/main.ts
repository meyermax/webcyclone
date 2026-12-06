// `clipboard.writeText` replaces what is on the clipboard; `readText` needs `clipboard = ["read"]`.
import { clipboard, documents, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      const active = documents.active();
      if (command === "author.copy-path.copy" && active !== undefined) {
        await clipboard.writeText(active.path);
        notifications.show("author.copy-path.copied", [{ name: "path", value: active.path }]);
      }
    },
  },
} satisfies Plugin;
