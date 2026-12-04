import { settings, toolWindows, type ListItem, type Plugin } from "webcyclone:plugin";
import { todos } from "./scan.ts";

export default {
  commandHandler: {
    run(command: string): void {
      if (command === "acme.todo.toggle") toolWindows.toggle("acme.todo.list");
      if (command === "acme.todo.refresh") toolWindows.refresh("acme.todo.list", undefined);
    },
  },
  toolWindowHandler: {
    listItems(_window: string): ListItem[] {
      const pattern = settings.get("acme.todo.pattern");
      return todos(pattern.tag === "text" ? pattern.val : "TODO");
    },
  },
  projectHandler: {
    event(): void {
      toolWindows.refresh("acme.todo.list", undefined);
    },
  },
} satisfies Plugin;
