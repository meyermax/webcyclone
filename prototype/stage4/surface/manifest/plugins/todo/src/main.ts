// Example 2: a tool window with a list. Not run by this probe: the format of the plugin folder only.
import { commands, project, documents, toolWindows, settings, type ListItem } from "webcyclone:plugin";
import { findTodos } from "./scan";

export async function listItems(window: string): Promise<ListItem[]> {
  const pattern = new RegExp(String(settings.get("acme.todo.pattern")));
  return findTodos(project, documents, pattern);
}

export async function run(command: string): Promise<void> {
  if (command === "acme.todo.toggle") toolWindows.toggle("acme.todo.list");
  if (command === "acme.todo.refresh") toolWindows.refresh("acme.todo.list", undefined);
}
