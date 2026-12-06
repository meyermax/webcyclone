import { project, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    async run(command) {
      if (command === "acme.census.count") {
        const entries = await project.readDirectory("");
        console.log(`entries in the root of the project: ${entries.length}`);
      }
    },
  },
} satisfies Plugin;
