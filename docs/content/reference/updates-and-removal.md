---
title: Updates and removal
description: Check what advances during an update, when Git sync reloads configuration, and which changes removal leaves in place.
---

# Updates and removal

`dot` and `dot up` sync and apply the selected configuration by default.
`dot rm` detaches supported integrations using the **current** configuration,
not a record of the last installation. Neither command rolls back earlier
changes if a later step fails.

## Update lifecycle

An update can change both the CLI and the configuration it runs:

| Stage | What happens |
|---|---|
| Wrapper bootstrap | Downloads a verified CLI if needed, even before help or a preview; see [Wrapper bootstrap](wrapper-and-self-update.md#wrapper-bootstrap) |
| CLI self-update | Before selecting update or removal tasks, an eligible binary checks for a newer release. Outside a preview, it [verifies the download](../guides/security-and-trust.md#release-downloads), installs it, and restarts. |
| Git sync | If selected, the repository task fetches and fast-forwards eligible branches in the checkout and active Git overlay |
| Remaining tasks | Apply the selected configuration, including any declarations pulled by sync |

When a sync advances the checkout, linked settings can change immediately
and the CLI reloads the new configuration before later tasks run. A
preview never fetches or merges. If sync fails, inspect the
[repository task](repository.md) before retrying.

Package installation ensures declared packages are present, not that every
application is at its latest version. See
[Package management](../guides/package-management.md#install-and-upgrade) for upgrades,
[AI agents](../guides/ai-agents.md) for agent dependencies, and
[Visual Studio Code](../guides/visual-studio-code.md#extensions) and
[Vim and Neovim](../guides/vim-and-neovim.md#first-launch-and-plugins) for editor
extensions and plugins.

## Control what advances

Each control affects a different part of the update:

| Control | Effect and limit |
|---|---|
| `DOTFILES_SKIP_SELF_UPDATE=1` | Keeps the current CLI version; wrapper bootstrap can still download a missing binary |
| `--no-git-sync` | Skips Git sync for the checkout and overlay; the CLI release check still runs |
| `--only "$selectors"` | Runs only the named tasks without disabling startup checks; add `--with-deps` for prerequisites |
| `--skip apm` | Leaves agent deployments alone; settings fragments and the APM binary are separate |
| `--skip recipe-versions` | Keeps existing custom package pins; recipe preparation can still use them |

There is no offline switch. A [preview](previews-and-side-effects.md)
can query remote services and run overlay scripts.

## Removal scope

Removal can update the CLI but never pulls new configuration. It replaces
managed home links with independent copies of their **current sources**,
removes matching hooks and launchers, and runs selected overlay removal
actions. By default an absent home destination stays absent. `--copy-missing`
can populate it too.

Removal doesn't restore backups or uninstall packages. Check the
[removal task list](task-reference.md#remove-tasks) before changing profiles,
switching overlays or deleting sources. A copy left behind can block a
future link. See [Remove or move dotfiles](../guides/remove-or-move-dotfiles.md)
for the order of operations.
