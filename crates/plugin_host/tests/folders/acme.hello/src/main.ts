import { notifications, type Argument, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command: string, _args: readonly Argument[]): void {
      if (command === "acme.hello.greet") {
        notifications.show("acme.hello.greeting", [{ name: "plugin", value: "acme.hello" }]);
      }
    },
  },
} satisfies Plugin;
