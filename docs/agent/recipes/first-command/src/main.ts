import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.greeter.greet") {
        notifications.show("acme.greeter.greeted", [{ name: "name", value: "world" }]);
        console.log("greeted the world");
      }
    },
  },
} satisfies Plugin;
