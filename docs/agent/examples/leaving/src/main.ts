// `leaving.mark` with a message while there is something to lose; `undefined` when it is over.
import { leaving, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.upload.start") {
        leaving.mark({ key: "leaving.upload", arguments: [] });
      } else if (command === "author.upload.done") {
        leaving.mark(undefined);
      }
    },
  },
} satisfies Plugin;
