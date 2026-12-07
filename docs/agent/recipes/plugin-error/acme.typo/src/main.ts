import { type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.typo.run") {
        console.log("ran");
      }
    },
  },
} satisfies Plugin;
