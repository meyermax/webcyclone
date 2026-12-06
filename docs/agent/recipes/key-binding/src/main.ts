import { type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.stamp.stamp") {
        console.log("stamped");
      }
    },
  },
} satisfies Plugin;
