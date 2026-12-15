# `key-binding`: contribution

A contribution: an array of tables `[[key-binding]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "key bindings": shortcuts of commands.

## `[[key-binding]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `command` (string, required): Id of the command. A third-party plugin names its own commands or `editor.open-file` (`contribution.foreign-command`); a built-in plugin any. A command that does not exist is not an error: the plugin that owns it may be absent.

  The keys of a third-party plugin are checked on the platform the application runs on: keys of the core or of a built-in plugin where both may work, their start, keys that type or edit text (a character, `space`, `enter`, `tab`, `backspace`, `delete`, Option with a character on macOS) unless the context is a window of the plugin (`tool-window == <its id>`), and the bindings past 200 are not registered (`keymap.taken`, `keymap.too-many`): the plugin is, with the problem at the line of the binding.
- `keys` (string, required): One or more keystrokes separated with spaces. A keystroke is modifiers and a key joined with dashes, all lowercase: `cmd-shift-a`, `ctrl-k ctrl-s`, `f5`. Modifiers: `ctrl`, `alt`, `shift`, `fn` and `cmd` (Command on macOS, Win on Windows, Super on Linux). A key is a single character, `f1` to `f35` or one of `backspace`, `back`, `delete`, `down`, `end`, `enter`, `escape`, `forward`, `home`, `insert`, `left`, `menu`, `pagedown`, `pageup`, `right`, `space`, `tab`, `up`.

  A modifier pressed and released twice in a row is written twice: `shift shift`. It is not a part of a chord.
- `platforms` (array of: one of `"macos"`, `"windows"`, `"linux"`): Where the binding works; empty means everywhere.
- `context` (string): When the binding works; absent means always. An expression over context keys the core sets: a key, `key == value`, `key != value`, `!`, `&&`, `||` and parentheses. Keys and values are ASCII letters, digits, `-`, `_` and `.`. `key != value` holds without the key too.

  The keys say what is focused. These are the ones a plugin may rely on:

  - `main-window`: the main window, whatever is focused in it, but not a palette over it;
  - `editor`: an editor tab;
  - `editor-language`: the language of the document in the editor tab, see `documents`: `editor-language == typescript`;
  - `tool-window`: a tool window, the value is its id: `tool-window == project-tree.project`;
  - `tool-window-content`: what is in the tool window: `tree`, `list`, `text`, `native`, `table` or `form`;
  - `view`: a tab of a native view, the value is the id of the `editor-view`: `view == git.diff`.

  A tool window that a built-in plugin draws may name one more, which holds while it has the focus (`tool-windows.native-content.key-context`): the terminal names `terminal`.

  A binding without a condition, or with one that holds in a palette too, such as `!editor`, takes its keys from the palette: Enter, Escape, the arrows, letters. Add `main-window` to leave them to it: `main-window && !editor`.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Errors

What the text names: `contribution.foreign-command`, `keymap.taken`, `keymap.too-many`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `key-binding` and does something a person sees: every file of its folder, [`examples/key-binding`](../examples/key-binding/). A plugin is a folder named by its id, here `author.keys`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Keys for a command: Ctrl+Alt+Shift+Y runs "Keys: Say Hello", which shows "Hello from the keys". A binding that
# takes keys of WebCyclone is not registered: the plugin is, with a problem at the line of the binding.
id = "author.keys"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.keys.hello"
title-key = "commands.hello"

[[key-binding]]
command = "author.keys.hello"
keys = "ctrl-alt-shift-y"

[[notification]]
id = "author.keys.said"
severity = "information"
text-key = "notifications.said"
```

### `src/main.ts`

```ts
// The keys run the command as Find Action does: `run` gets its id.
import { notifications, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command === "author.keys.hello") {
        notifications.show("author.keys.said", []);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Keys"

[commands]
hello = "Keys: Say Hello"

[notifications]
said = "Hello from the keys"
```

## JSON Schema of an entry of `[[key-binding]]`

```json
{
  "type": "object",
  "properties": {
    "command": {
      "description": "Id of the command. A third-party plugin names its own commands or `editor.open-file` (`contribution.foreign-command`); a built-in plugin any. A command that does not exist is not an error: the plugin that owns it may be absent.\n\nThe keys of a third-party plugin are checked on the platform the application runs on: keys of the core or of a built-in plugin where both may work, their start, keys that type or edit text (a character, `space`, `enter`, `tab`, `backspace`, `delete`, Option with a character on macOS) unless the context is a window of the plugin (`tool-window == <its id>`), and the bindings past 200 are not registered (`keymap.taken`, `keymap.too-many`): the plugin is, with the problem at the line of the binding.",
      "type": "string"
    },
    "keys": {
      "description": "One or more keystrokes separated with spaces. A keystroke is modifiers and a key joined with dashes, all lowercase: `cmd-shift-a`, `ctrl-k ctrl-s`, `f5`. Modifiers: `ctrl`, `alt`, `shift`, `fn` and `cmd` (Command on macOS, Win on Windows, Super on Linux). A key is a single character, `f1` to `f35` or one of `backspace`, `back`, `delete`, `down`, `end`, `enter`, `escape`, `forward`, `home`, `insert`, `left`, `menu`, `pagedown`, `pageup`, `right`, `space`, `tab`, `up`.\n\nA modifier pressed and released twice in a row is written twice: `shift shift`. It is not a part of a chord.",
      "type": "string"
    },
    "platforms": {
      "description": "Where the binding works; empty means everywhere.",
      "type": "array",
      "items": {
        "type": "string",
        "enum": [
          "macos",
          "windows",
          "linux"
        ]
      }
    },
    "context": {
      "description": "When the binding works; absent means always. An expression over context keys the core sets: a key, `key == value`, `key != value`, `!`, `&&`, `||` and parentheses. Keys and values are ASCII letters, digits, `-`, `_` and `.`. `key != value` holds without the key too.\n\nThe keys say what is focused. These are the ones a plugin may rely on:\n\n- `main-window`: the main window, whatever is focused in it, but not a palette over it;\n- `editor`: an editor tab;\n- `editor-language`: the language of the document in the editor tab, see `documents`: `editor-language == typescript`;\n- `tool-window`: a tool window, the value is its id: `tool-window == project-tree.project`;\n- `tool-window-content`: what is in the tool window: `tree`, `list`, `text`, `native`, `table` or `form`;\n- `view`: a tab of a native view, the value is the id of the `editor-view`: `view == git.diff`.\n\nA tool window that a built-in plugin draws may name one more, which holds while it has the focus (`tool-windows.native-content.key-context`): the terminal names `terminal`.\n\nA binding without a condition, or with one that holds in a palette too, such as `!editor`, takes its keys from the palette: Enter, Escape, the arrows, letters. Add `main-window` to leave them to it: `main-window && !editor`.",
      "type": "string"
    }
  },
  "required": [
    "command",
    "keys"
  ],
  "additionalProperties": false
}
```

