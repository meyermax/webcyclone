// A plugin of two modules: a command that reads its own setting and refreshes a tool window, the tool window
// with a text, a service that waits — a file it may not read —, an error of its own.
import { ApiError, documents, settings, toolWindows, apiVersion } from "webcyclone:plugin";
import { greet } from "./lib/greet.js";

console.log("loaded", apiVersion);

export default {
  commandHandler: {
    async run(command, args) {
      if (command === "hello.fail") {
        throw new ApiError({ code: "hello.failed", message: "asked to fail", fix: "do not ask" });
      }
      const name = settings.get("acme.hello.name");
      toolWindows.refresh("hello.window", undefined);
      console.info("greeted", name.val, args.length);
    },
  },
  toolWindowHandler: {
    async text(window) {
      const name = settings.get("acme.hello.name");
      const read = await documents.read("/project/README.md").catch((error) => `${error.code}`);
      return `${greet(name.val)} ${window} ${read}`;
    },
  },
};
