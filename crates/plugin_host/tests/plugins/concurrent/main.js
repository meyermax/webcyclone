// Two calls in one instance at once: a command that waits for a service and an event that never ends. Each has
// its own limit.
import { background } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "count") {
        console.log("count");
        return;
      }
      console.log("sleeping");
      await background.sleep(Number(command.split(".")[1]));
      console.log("woke");
    },
  },
  toolWindowHandler: {
    event() {
      console.log("looping");
      for (;;) {}
    },
  },
};
