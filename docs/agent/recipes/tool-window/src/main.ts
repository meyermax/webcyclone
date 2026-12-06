import { toolWindows, type ListItem, type Plugin } from "webcyclone:plugin";

const LIST = "acme.tasks.list";
const tasks: string[] = ["Write the tests"];

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.tasks.toggle") {
        toolWindows.toggle(LIST);
      } else if (command === "acme.tasks.add") {
        tasks.push(`Task ${tasks.length + 1}`);
        toolWindows.refresh(LIST, undefined);
      }
    },
  },
  toolWindowHandler: {
    listItems(): ListItem[] {
      console.log(`listed ${tasks.length} tasks: ${tasks.join(", ")}`);
      return tasks.map((task, index) => ({
        id: String(index),
        label: { tag: "data", val: task },
        matches: [],
      }));
    },
  },
} satisfies Plugin;
