# Recipe: a tool window with a list

A plugin with a tool window: a panel at the side or the bottom of the window of the project with a list, and a command that shows and hides it. The plugin describes the list as data; WebCyclone draws it. You read what the window shows the person with `tool-windows.content`.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. The plugin

```sh
webcyclone ctl plugins.create --json '{"id": "acme.tasks", "name": "Tasks"}'
```

```json
{
  "change": "a3775fa5e15bae4a8081f73e1e97cb964e1084d0",
  "files": [
    "plugin.toml",
    "src/main.ts",
    "strings/en.toml",
    "tsconfig.json",
    "webcyclone.d.ts"
  ],
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.tasks",
  "id": "acme.tasks"
}
```

A `[[tool-window]]` has an id, a title, a `location` (`left`, `right` or `bottom`), an icon, a `content` (`list`, `tree`, `text`, `table` or `form`) and a `toggle-command` of the plugin that shows and hides it. `actions` are buttons on its title bar, each a command of the plugin.

```toml plugin.toml
id = "acme.tasks"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.tasks.toggle"
title-key = "commands.toggle"

[[command]]
id = "acme.tasks.add"
title-key = "commands.add"

[[tool-window]]
id = "acme.tasks.list"
title-key = "windows.list"
location = "bottom"
icon = { action = "plugin" }
toggle-command = "acme.tasks.toggle"
content = "list"
open-at-start = false
actions = [{ command = "acme.tasks.add", icon = { action = "run" } }]
```

```toml strings/en.toml
name = "Tasks"

[commands]
toggle = "Tasks: Show or Hide"
add = "Tasks: Add a Task"

[windows]
list = "Tasks"
```

WebCyclone asks the plugin for the items when it shows the window (`listItems` of `toolWindowHandler`) and again after the plugin calls `toolWindows.refresh`. The toggle command calls `toolWindows.toggle`. An item has a stable `id` and a `label`: `{ tag: "data", val: … }` is shown as it is.

```ts src/main.ts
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
      return tasks.map((task, index) => ({
        id: String(index),
        label: { tag: "data", val: task },
        matches: [],
      }));
    },
  },
} satisfies Plugin;
```

```sh
webcyclone ctl changes.commit --json '{"plugin": "acme.tasks", "message": "a window of tasks"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "found": [],
  "paths": [
    "plugins/acme.tasks/plugin.toml",
    "plugins/acme.tasks/src/main.ts",
    "plugins/acme.tasks/strings/en.toml"
  ]
}
```

```sh
webcyclone ctl plugins.reload --json '{"plugin": "acme.tasks"}'
```

```json
{
  "plugin": {
    "account": {
      "busiest_code_microseconds": 0,
      "calls": 0,
      "code_microseconds": 0,
      "errors": 0,
      "reloads": 0,
      "total_microseconds": 0,
      "worst_microseconds": 0
    },
    "asking": false,
    "draft_differs": false,
    "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.tasks",
    "frozen": false,
    "id": "acme.tasks",
    "name": "Tasks",
    "origin": "global",
    "permissions": [],
    "port": {
      "state": "none"
    },
    "problems": [],
    "state": "sleeping",
    "version": "0.1.0"
  }
}
```

## 2. Show it, read it, change it

The toggle command shows the window; WebCyclone asks for the items.

```sh
webcyclone ctl commands.execute --json '{"command": "acme.tasks.toggle"}'
```

```json
{
  "command": "acme.tasks.toggle",
  "milliseconds": 3
}
```

`tool-windows.content` answers what the window shows the person: it asks the plugin for the content as the window does — the same call of `toolWindowHandler`, the same limits — and gives the elements as the window draws them, with the title and what the person selected. It works also when the screen does not draw the window of the project.

```sh
webcyclone ctl tool-windows.content --json '{"window": "acme.tasks.list"}'
```

```json
{
  "elements": [
    {
      "busy": false,
      "expandable": false,
      "expanded": false,
      "id": "0",
      "label": "Write the tests"
    }
  ],
  "first": 0,
  "kind": "list",
  "plugin": "acme.tasks",
  "title": "Tasks",
  "total": 1,
  "truncated": 0,
  "window": "acme.tasks.list"
}
```

The button of the window runs `acme.tasks.add`; so can you, and read the window again:

```sh
webcyclone ctl commands.execute --json '{"command": "acme.tasks.add"}'
```

```json
{
  "command": "acme.tasks.add",
  "milliseconds": 3
}
```

```sh
webcyclone ctl tool-windows.content --json '{"window": "acme.tasks.list"}'
```

```json
{
  "elements": [
    {
      "busy": false,
      "expandable": false,
      "expanded": false,
      "id": "0",
      "label": "Write the tests"
    },
    {
      "busy": false,
      "expandable": false,
      "expanded": false,
      "id": "1",
      "label": "Task 2"
    }
  ],
  "first": 0,
  "kind": "list",
  "plugin": "acme.tasks",
  "title": "Tasks",
  "total": 2,
  "truncated": 0,
  "window": "acme.tasks.list"
}
```

A window shown by an agent does not take the focus from the person. Reading shows, focuses and selects nothing: a window that is not open is refused with `tool-windows.hidden`, whose `fix` names the command that shows it. When the window has nothing, `message` is what the person reads there; when `listItems` throws, `plugin_error` is its error.

## See also

- A tree, a text, a table or a form instead of a list, and what the person does in the window (`event` of `toolWindowHandler`): the extension points in [the overview](../README.md). `tool-windows.content` reads each of them: a tree a level at a time with `parent`, a table with its columns from `first`, `count` at a time (see [methods.md](../methods.md)).
- A plugin's memory is gone when it loads again: keep what must stay with the `storage` service.
