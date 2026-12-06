// The command of the button shows and hides the window; `listItems` gives what the list shows.
import { toolWindows, type ListItem, type Plugin } from "webcyclone:plugin";

const notes: ListItem[] = [
  { id: "milk", label: { tag: "data", val: "Buy milk" }, matches: [] },
  { id: "call", label: { tag: "data", val: "Call Ada" }, matches: [], detail: "today" },
];

export default {
  commandHandler: {
    run(command) {
      if (command === "author.notes.toggle") {
        toolWindows.toggle("author.notes.list");
      }
    },
  },
  toolWindowHandler: {
    listItems(window) {
      return window === "author.notes.list" ? notes : [];
    },
  },
} satisfies Plugin;
