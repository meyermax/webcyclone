import { settings, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.welcome.say") {
        const greeting = settings.get("acme.welcome.greeting");
        if (greeting.tag === "text") {
          console.log(`${greeting.val}, world`);
        }
      }
    },
  },
} satisfies Plugin;
