---
title: Agent settings
description: Manage Copilot CLI, GitHub Copilot App and ChatGPT desktop preferences alongside Codex settings, with per-machine overrides.
---

# Agent settings

Set individual Copilot and Codex preferences without replacing the entire
settings file. For skills, plugins, or instructions shared across projects,
use [APM packages](apm-packages.md).

| Task detail | Value |
|---|---|
| Selector | `agent-settings` |
| Commands | `up` |
| Availability | Configured harness settings |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | None |
| Implementation | [ai/agent_settings.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/ai/agent_settings.rs) |

## What it does

Dotfiles merges declared keys into the application's existing document.
For example, changing whether Copilot shows the branch in its footer
leaves the other footer preferences alone. A change made in the app to a
managed key can be overwritten on the next update.

## Configuration

Declare settings in
[conf/agent-settings.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/agent-settings.toml)
under `[<category>.<target>]` sections:

```toml
[base.copilot]
footer.showBranch = true

[base.codex]
model_reasoning_effort = "medium"
```

| Target | Document |
|---|---|
| `copilot` | `~/.copilot/settings.json` |
| `copilot-app` | `user_settings` in the existing `~/.copilot/data.db` |
| `codex` | `$CODEX_HOME/config.toml`, defaulting to `~/.codex/config.toml` |

An unset or empty `CODEX_HOME` falls back to `~/.codex/config.toml`; a nonempty
value must be an absolute path (changing it doesn't migrate or delete the old
file, so run dotfiles with the same environment as Codex).

The `[base.codex.desktop]` table maps to `[desktop]` in the Codex file.
It includes the ChatGPT desktop conversation detail and high contrast
preferences. Desktop key names can change between app releases.

Write keys as dotted paths or nested tables (for example `[base.copilot.footer]`).
Non-empty nested tables flatten to dot-separated leaf keys so undeclared and
harness-owned sibling keys stay untouched; empty tables (`{}`) stay leaf empty
tables. Existing files must parse as valid JSON objects or TOML tables
(malformed files fail rather than being overwritten), updates are atomic, and if
the settings path is a symlink the target file is updated while keeping the link
intact.

Duplicate key names along a managed path inside an existing JSON object stop
preview and apply without rewriting the file; resolve the duplicate first and
retry.

Numbers must be finite (including inside arrays and tables), and conflicting
leaf or parent/child keys fail loading (`footer = false` or `footer = {}`
conflicts with `footer.showBranch = true`). Conflicts within either source are
rejected before overlay merging, and merged parent/child keys are validated too.

An overlay overrides an exact, case-sensitive leaf key for the same harness
while leaving sibling keys intact. Removing a declaration leaves the stored
value in place. Skills, plugins, hooks, and MCP servers belong in
[AI agents](../guides/ai-agents.md), not here.

Dotfiles checks declaration and file syntax, not whether the application still
recognizes every key; consult upstream docs such as
[Codex configuration](https://developers.openai.com/codex/config-basic/) when
choosing keys, and check project or policy layers if a stored value appears
overridden.

## Copilot App preferences

::: warning These defaults apply on every profile with an initialized app
The shared configuration sets `sessions.permissionMode` to `allow-all`,
skips confirmation for archiving sessions, closing terminals and deleting
chats or sessions, and sets both archive and deletion timers to one day.
The app enforces these settings. Restoring a longer retention period later
cannot recover deleted sessions.
:::

Review `[base.copilot-app]` before applying. Edit the declarations or override
individual keys in a private overlay. Use unquoted dotted keys such as
`notifications.sound.enabled`. Only the preferences listed in the shipped
table are supported. For `workspace.storageLocation`, a leading `~/` expands
to the current user's home directory.

Open the app once to create its database. Dotfiles skips this target if the
database is absent and needs Python 3 with SQLite when it's present. Close
the app before applying and reopen it to load the changes. Preview and logs
list changed preference names, not their values.

Dotfiles applies settings files first. If a file fails, the summary counts
the database as not attempted. A later database failure leaves completed
file changes in place. Retry to apply the remaining changes.

Dotfiles updates changed preferences in one transaction without replacing
the database or managing accounts, metadata, sessions or workflows. This is
an internal app schema, not a public settings API. If the database is locked
or a managed preference changes during the update, close the app and retry.
If the schema is incompatible, leave the database intact and check the
adapter against the installed app version.

## Preview and apply

Preview the destination files and a bounded diff of the changes. Omit
`-v` to list the files without displaying their contents.

```sh
dot -n -o agent-settings -v
```

Review the diff locally because unchanged lines can contain private values.
The dry-run log can retain this diff even without `-v`.
If an existing file is malformed, fix it
without discarding unrelated keys before
[applying](task-reference.md#preview-and-apply), then inspect the saved file
(and any project/policy overrides if the harness behaves differently).

## See what changed

The managed key count covers the whole document, not just the keys that
changed. Run `dot log --task agent-settings -v` after an update
to see each key written successfully. For an older run, set `run_id` to
its ID from `dot log -l` and add `--id "$run_id"`.
For example, `configured codex:features.memories: false -> true` shows a
preference that dotfiles restored. `<missing>` marks a new key. The log
shows boolean values but redacts other values, including strings and arrays.
Key names remain visible, so review logs before sharing them.

## Removal

This task has no removal action. Deleting a declaration leaves the stored
preference behind. Edit or remove the key directly in the harness's config file
when you no longer want it.
