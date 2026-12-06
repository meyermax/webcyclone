// `run` gets the id of the command and its arguments, checked by the core against its parameters. Throwing an
// `ApiError` ends it with that error, which the person sees.
import { ApiError, notifications, type Plugin } from "webcyclone:plugin";

let count = 0;

export default {
  commandHandler: {
    run(command, args) {
      if (command !== "author.counter.add") {
        throw new ApiError({ code: "author.unknown-command", message: `no command ${command}` });
      }
      const step = args.find((arg) => arg.name === "step")?.value;
      count += step?.tag === "integer" ? step.val : 1;
      notifications.show("author.counter.count", [{ name: "count", value: String(count) }]);
    },
  },
} satisfies Plugin;
