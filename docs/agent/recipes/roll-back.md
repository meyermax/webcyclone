# Recipe: rolling changes back

Every change an agent makes to the configuration — a plugin created, files of a plugin committed, a setting, keys, a recording — is a commit of a repository WebCyclone keeps for the folder of the settings. `changes.rollback` takes back one change, or every change of an agent after one, without touching what the person did.

Every call below is a call of `webcyclone ctl`; through MCP it is the tool of the same name with the same JSON as arguments. The answers are the ones WebCyclone gave when its tests ran this page; ids of changes, times, durations and directories differ on your machine. See [the overview](../README.md) for how to connect.

## 1. Some changes

`--agent` names you; the person sees the name with each change, in a notification with Undo. Here the calls go without it, so the agent is `ctl`.

```sh
webcyclone ctl settings.set --json '{"key": "terminal.option-as-meta", "value": true}'
```

```json
{
  "change": "a3775fa5e15bae4a8081f73e1e97cb964e1084d0",
  "key": "terminal.option-as-meta",
  "origin": "user",
  "value": true
}
```

```sh
webcyclone ctl plugins.create --json '{"id": "acme.scratch", "name": "Scratch"}'
```

```json
{
  "change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
  "files": [
    "plugin.toml",
    "src/main.ts",
    "strings/en.toml",
    "tsconfig.json",
    "webcyclone.d.ts"
  ],
  "folder": "/Users/me/Library/Application Support/webcyclone/plugins/acme.scratch",
  "id": "acme.scratch"
}
```

```sh
webcyclone ctl settings.set --json '{"key": "editor.autosave", "value": false}'
```

```json
{
  "change": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
  "key": "editor.autosave",
  "origin": "user",
  "value": false
}
```

## 2. The history

`changes.list` gives the latest changes first: who (`by`, `agent`), with which method, the files, and what a change rolled back. `found` is an edit someone made on the disk outside of the API, kept as it was; `initial` is the configuration as it was when the repository was made.

```sh
webcyclone ctl changes.list
```

```json
{
  "changes": [
    {
      "agent": "ctl",
      "by": "agent",
      "id": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
      "kind": "agent",
      "method": "settings.set",
      "paths": [
        "settings.toml"
      ],
      "subject": "set editor.autosave to false",
      "time": "2026-12-06T10:00:02Z"
    },
    {
      "agent": "ctl",
      "by": "agent",
      "id": "20c327b9dea28a63ac16ddb73b9f37b7822dd317",
      "kind": "agent",
      "method": "plugins.create",
      "paths": [
        "plugins/acme.scratch/plugin.toml",
        "plugins/acme.scratch/src/main.ts",
        "plugins/acme.scratch/strings/en.toml",
        "plugins/acme.scratch/tsconfig.json",
        "plugins/acme.scratch/webcyclone.d.ts"
      ],
      "subject": "created the plugin acme.scratch",
      "time": "2026-12-06T10:00:02Z"
    },
    {
      "agent": "ctl",
      "by": "agent",
      "id": "a3775fa5e15bae4a8081f73e1e97cb964e1084d0",
      "kind": "agent",
      "method": "settings.set",
      "paths": [
        "settings.toml"
      ],
      "subject": "set terminal.option-as-meta to true",
      "time": "2026-12-06T10:00:01Z"
    },
    {
      "by": "webcyclone",
      "id": "25abd781a150c231f73c88a5718ecff58b577498",
      "kind": "initial",
      "paths": [],
      "subject": "The configuration as it was",
      "time": "2026-12-06T10:00:00Z"
    }
  ]
}
```

## 3. Roll back one change

With `change`, the one change. The files are written back as they were before it, as a new commit: the history is not rewritten, and a rollback can be rolled back too. Plugins follow — a created one is removed, a changed one loaded again.

```sh
webcyclone ctl changes.rollback --json '{"change": "20c327b9dea28a63ac16ddb73b9f37b7822dd317"}'
```

```json
{
  "change": "ec21aacac30b18dfde57edef450cd92e8125566e",
  "paths": [
    "plugins/acme.scratch/plugin.toml",
    "plugins/acme.scratch/src/main.ts",
    "plugins/acme.scratch/strings/en.toml",
    "plugins/acme.scratch/tsconfig.json",
    "plugins/acme.scratch/webcyclone.d.ts"
  ],
  "plugins": [
    "acme.scratch"
  ],
  "rolled_back": [
    "20c327b9dea28a63ac16ddb73b9f37b7822dd317"
  ]
}
```

## 4. Roll back everything after a change

With `since`, every change of an agent after the one named that is in force, as one commit. Here: everything after the first setting — the second setting; the plugin and its rollback cancel each other out.

```sh
webcyclone ctl changes.rollback --json '{"since": "a3775fa5e15bae4a8081f73e1e97cb964e1084d0"}'
```

```json
{
  "change": "c96a828d20bf12de39a6be15c1971b7b73ee1750",
  "paths": [
    "settings.toml"
  ],
  "plugins": [],
  "rolled_back": [
    "56a38d3f9e546214cb5b866d6792cfd0b77506e2"
  ]
}
```

```sh
webcyclone ctl changes.list --json '{"limit": 3}'
```

```json
{
  "changes": [
    {
      "agent": "ctl",
      "by": "agent",
      "id": "c96a828d20bf12de39a6be15c1971b7b73ee1750",
      "kind": "rollback",
      "method": "changes.rollback",
      "paths": [
        "settings.toml"
      ],
      "subject": "Roll back: set editor.autosave to false",
      "time": "2026-12-06T10:00:02Z"
    },
    {
      "agent": "ctl",
      "by": "agent",
      "id": "ec21aacac30b18dfde57edef450cd92e8125566e",
      "kind": "rollback",
      "method": "changes.rollback",
      "paths": [
        "plugins/acme.scratch/plugin.toml",
        "plugins/acme.scratch/src/main.ts",
        "plugins/acme.scratch/strings/en.toml",
        "plugins/acme.scratch/tsconfig.json",
        "plugins/acme.scratch/webcyclone.d.ts"
      ],
      "subject": "Roll back: created the plugin acme.scratch",
      "time": "2026-12-06T10:00:02Z"
    },
    {
      "agent": "ctl",
      "by": "agent",
      "id": "56a38d3f9e546214cb5b866d6792cfd0b77506e2",
      "kind": "agent",
      "method": "settings.set",
      "paths": [
        "settings.toml"
      ],
      "rolled_back_by": "c96a828d20bf12de39a6be15c1971b7b73ee1750",
      "subject": "set editor.autosave to false",
      "time": "2026-12-06T10:00:02Z"
    }
  ]
}
```

Without `change` and `since`, `changes.rollback` takes back the last change of an agent that is not rolled back yet — a rollback too, so calling it twice brings the change back.

The answer comes when the files are written and every open project has read the settings and the keymap again: a `settings.list` or `commands.list` right after it shows the values and keys of the files. A plugin follows on its own a moment later: one the rollback removed leaves `plugins.list`, one whose code it changed is loaded again.

## When a rollback is refused

Nothing is written then, and the error says why:

- `changes.rollback-conflict` — lines of the change were changed later, by a person or another change; the error names the paths and the later changes, and its `fix` says what to do: later changes of agents roll back together with it (`since` the change before it), an edit the person saved is theirs — ask them, or write the lines back yourself and commit them.
- `changes.changed-meanwhile` — a file changed while it was written; call again.
- `changes.not-rollable` — the change is an edit found on the disk or the first snapshot: they are the person's.
- `changes.no-git` — WebCyclone found no `git` on this machine; every method that changes the configuration needs it, reading does not.

Edit files of a plugin yourself? Commit them with `changes.commit` right after, before you run anything: each edit is then a change of its own and rolls back alone. An edit you have not committed in a plugin you made or changed last stays yours — running or reloading the plugin leaves it, and a rollback of a change of that plugin takes it along, committed as yours first — but a file of it the person saved in WebCyclone is theirs (`found`).

To take back everything you did, call `changes.rollback` with `since` the change right before your first one in `changes.list` — the change of kind `initial` when nothing came before: `since` rolls back what came after the change it names, not that change itself.
