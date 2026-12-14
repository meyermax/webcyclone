import { ApiError, notifications, settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command !== "acme.letters.count") {
        throw new ApiError({
          code: "acme.letters.unknown-command",
          message: `the plugin has no code for the command ${command}`,
          fix: "handle the command in src/main.ts",
        });
      }
      const value = settings.get("acme.letters.word");
      const word = value.tag === "text" ? value.val : "";
      notifications.show("acme.letters.counted", [
        { name: "word", value: word },
        { name: "count", value: String(word.length) },
      ]);
    },
  },
} satisfies Plugin;
