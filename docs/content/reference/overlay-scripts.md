---
title: Overlay scripts
description: Declare private overlay setup and removal scripts in conf/scripts.toml, understand script selectors, and implement the check, preview, apply, and remove protocol.
---

# Overlay scripts

Use an overlay script for private setup that a package, file, service, or
settings declaration can't express. Review it before previewing changes:
even the code that checks your machine runs with your account's privileges.

| Task detail | Value |
|---|---|
| Selector | `script-<normalized-name>` for each active declaration |
| Commands | `update`, `remove` |
| Availability | Active private overlay script declarations |
| Task dependencies | None |
| Implementation | [overlay/scripts.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/overlay/scripts.rs) |

## What it does

Each active entry in a private overlay's `conf/scripts.toml` becomes a task for
updates and removals. The console shows each script's name, result, and
output separately. Dotfiles ignores a script declaration file in the main
checkout.

Script tasks are discovered at startup and again after a repository sync reload,
never added dynamically while other tasks are running.

## Configuration

```toml title="dotfiles-private/conf/scripts.toml (example)"
[[linux.scripts]]
name = "Configure private workstation"
path = "scripts/configure-workstation.sh"
description = "Apply workstation settings that are not already in place"
```

Give each script a nonempty name and a path. The description is optional.
Dotfiles takes words made of ASCII letters and digits, lowercases them, and
joins them with hyphens. The resulting selector must be unique. Here it's
`script-configure-private-workstation`.

The Linux section keeps this shell script off Windows. For Windows-only
work, use `[[windows.scripts]]` with a PowerShell script.

Scripts run from the overlay root and must stay inside it even after
resolving symlinks. Files ending in `.ps1` (any case) use PowerShell,
with Windows PowerShell as a fallback on Windows. Other extensions require
a POSIX shell.

## Script protocol

Implement every mode before enabling a script:

| Invocation | Required behavior |
|---|---|
| `--check` | Inspect only. Exit 0 when configured, 1 when work is needed, or another non-zero value on failure. |
| No flag | Apply needed changes; repeated runs must leave already-correct state alone. Fail with a non-zero exit on errors. |
| `--dryrun` | Describe needed changes without applying them. Note the spelling. |
| `--remove` | Conservatively remove the script's managed state. |

An update applies or previews changes only when the check returns 1.
Removal reverses the interpretation: 0 means there's state to remove and
1 means there's nothing to do. A removal preview runs only the check,
never the script's removal or preview action. Missing or unreadable scripts
fail, including files that disappear between inspection and execution.

For a script that can leave partial state behind, set `check_remove = true` on its
entry and implement `--check-remove`. Return 0 whenever managed state needs cleanup
(including after a failed apply) and 1 only when it is absent; any other exit code
stops removal. The probe must never modify state.

## Preview and remove

::: warning Review the script before either preview
Both commands execute script code. An update preview runs `--check` and
can also run `--dryrun`. A removal preview runs `--check` or `--check-remove`.
The CLI can't enforce read-only behavior or roll back a partial change.
Test each mode in an [isolated fixture](../development/writing-tests.md#confine-every-writable-path)
before enabling the script on a real machine.
:::

With an [active overlay](../guides/private-overlays.md#select-and-preview), target the
selector produced by the declaration above:

```sh
dotfiles update --only script-configure-private-workstation --dry-run
dotfiles remove --only script-configure-private-workstation --dry-run
```

Check that the reported work matches the intended scope. After you
[apply the reviewed change](task-reference.md#preview-and-apply), inspect
the resulting state rather than treating exit code 0 as proof.

Keep the original overlay, script, and profile available until removal finishes, and
keep private values out of script output since it can appear in the console and run log.
