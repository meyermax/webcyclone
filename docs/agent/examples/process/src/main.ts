// Starts the program as the process of the contribution and reads its output up to its end. The output is bytes:
// this one is ASCII.
import { notifications, processes, type Plugin } from "webcyclone:plugin";

async function output(process: number): Promise<string> {
  let text = "";
  for (;;) {
    const part = await processes.read(process);
    if (part.tag === "exited") {
      return text;
    }
    if (part.tag === "standard") {
      text += String.fromCharCode(...part.val);
    }
  }
}

export default {
  commandHandler: {
    async run(command) {
      if (command === "author.system.name") {
        const process = await processes.start("author.system.uname", {
          program: "uname",
          arguments: ["-s"],
          environment: [],
        });
        const name = (await output(process)).trim();
        notifications.show("author.system.said", [{ name: "name", value: name }]);
      }
    },
  },
} satisfies Plugin;
