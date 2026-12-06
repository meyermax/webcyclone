// The top level reads the state when the plugin is loaded; `event` of `projectHandler` hears the changes after it.
import { project, statusBar, type Plugin } from "webcyclone:plugin";

function show(trusted: boolean) {
  statusBar.update("author.trusted.state", {
    text: { key: trusted ? "status.trusted" : "status.untrusted", arguments: [] },
    level: trusted ? "normal" : "warning",
  });
}

show(project.isTrusted());

export default {
  projectHandler: {
    event(event) {
      if (event.tag === "trust-changed") {
        show(event.val);
      }
    },
  },
} satisfies Plugin;
