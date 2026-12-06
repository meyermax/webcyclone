// `treeChildren` gives the nodes under `parent`, the top level without it; `event` hears what the person did.
import { notifications, toolWindows, type Plugin, type TreeNode } from "webcyclone:plugin";

function node(id: string, label: string, expandable: boolean): TreeNode {
  return { id, label: { tag: "data", val: label }, matches: [], expandable, expanded: expandable, busy: false };
}

export default {
  toolWindowHandler: {
    treeChildren(window, parent) {
      if (parent === undefined) {
        return [node("fruits", "Fruits", true)];
      }
      return parent === "fruits" ? [node("apple", "Apple", false), node("pear", "Pear", false)] : [];
    },
    event(window, event) {
      if (event.tag === "activated" && event.val !== "fruits") {
        notifications.show("author.fruits.chosen", [{ name: "fruit", value: event.val }]);
      }
    },
  },
  commandHandler: {
    run(command) {
      if (command === "author.fruits.toggle") {
        toolWindows.toggle("author.fruits.tree");
      }
    },
  },
} satisfies Plugin;
