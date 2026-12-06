// `commands.execute` starts a command and returns at once, without its result.
import { commands, notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command, args) {
      if (command === "author.chain.start") {
        commands.execute("author.chain.step", [{ name: "step", value: { tag: "integer", val: 2 } }]);
      } else if (command === "author.chain.step") {
        const step = args.find((arg) => arg.name === "step")?.value;
        notifications.show("author.chain.said", [{ name: "step", value: step?.tag === "integer" ? String(step.val) : "?" }]);
      }
    },
  },
} satisfies Plugin;
