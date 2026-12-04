// Example 1: a command. Not run by this probe: the format of the plugin folder only. The SDK and its
// types come from step 2 (the contract 0.4.0) and step 12; the names below are a sketch.
import { notifications, type Argument } from "webcyclone:plugin";

export async function run(command: string, _args: Argument[]): Promise<void> {
  if (command === "acme.hello.greet") {
    notifications.show("acme.hello.greeting", [{ name: "plugin", value: "acme.hello" }]);
  }
}
