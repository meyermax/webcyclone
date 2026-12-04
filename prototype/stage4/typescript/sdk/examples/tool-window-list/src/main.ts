// A tool window with a list: the TODO lines of the open documents; Enter opens the line.
import { commands, documents, toolWindows, type ListItem, type Plugin } from "webcyclone:plugin";
import { findTodos, type Todo } from "./todos.ts";

const WINDOW = "acme.todo.list";
const found = new Map<string, Todo>();

export default {
  commandHandler: {
    async run(_command, _args) {
      toolWindows.toggle(WINDOW);
    },
  },
  documentHandler: {
    async event(event) {
      if (event.tag === "lost" || event.tag === "changed" || event.tag === "opened" || event.tag === "closed") {
        toolWindows.refresh(WINDOW, undefined);
      }
    },
  },
  toolWindowHandler: {
    async listItems(_window): Promise<ListItem[]> {
      found.clear();
      const items: ListItem[] = [];
      for (const document of documents.openDocuments()) {
        const text = documents.text(document.path)?.text ?? "";
        for (const todo of findTodos(document.path, text)) {
          found.set(todo.id, todo);
          items.push({ id: todo.id, label: todo.text, matches: [], detail: `${todo.path}:${todo.line + 1}` });
        }
      }
      return items;
    },
    async event(_window, event) {
      const todo = event.tag === "activated" ? found.get(event.val) : undefined;
      if (todo !== undefined) {
        commands.execute("editor.open-file", [
          { name: "path", value: { tag: "text", val: todo.path } },
          { name: "line", value: { tag: "integer", val: todo.line } },
        ]);
      }
    },
  },
} satisfies Plugin;
