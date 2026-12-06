// `show` and `toggle` place the window; `refresh` says that its content changed, so the core asks `text` again.
import { toolWindows, type Plugin } from "webcyclone:plugin";

const WINDOW = "author.clock-window.window";
let shown = 0;

export default {
  commandHandler: {
    run(command) {
      if (command === "author.clock-window.show") {
        shown += 1;
        toolWindows.show(WINDOW, true);
        toolWindows.refresh(WINDOW, undefined);
      } else if (command === "author.clock-window.toggle") {
        toolWindows.toggle(WINDOW);
      }
    },
  },
  toolWindowHandler: {
    text() {
      return `Shown ${shown} times`;
    },
  },
} satisfies Plugin;
