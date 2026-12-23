---
title: Everyday commands
description: Find everyday dotfiles commands to preview and apply changes with dot up, inspect a failure with dot log, or validate configuration with dot check.
---

# Everyday commands

**Running `dot` alone applies an update.** If you edited a file that's
already linked, just reload the app. If you changed which files should be
linked, preview the links instead. For exact syntax and option combinations,
see [Commands and flags](../reference/cli-reference.md).

## Choose a command

These examples use the [installed launcher](quickstart.md#5-verify-the-installation).
If you've moved the checkout, [repair the launcher and links](remove-or-move-dotfiles.md#move-a-checkout)
first. [Review overlay scripts](../reference/previews-and-side-effects.md#dry-run-scope)
before previewing: even a dry run can execute them and save your overlay choice.

| Goal | Start here |
|---|---|
| [Find the file to edit](#inspect-a-managed-path) | `dot why .config/git/config` |
| [Validate the checkout](#check-configuration) | `dot check` |
| [Preview just the home links](#select-tasks) | `dot -n -o symlinks` |
| [Preview an update](#update) | `dot up -n` |
| [Read the latest run](#logs) | `dot log` |
| [Find an update attempt, excluding previews](#find-a-failed-update) | `dot log -l -c up --mode apply` |
| [Preview removal](remove-or-move-dotfiles.md) | `dot rm -n` |

## Update

A preview can tell you that new commits are available, but it doesn't
fetch them. **Both previews below use your local files.** A normal update
can then pull new settings and apply changes you didn't see in the preview.

| During apply | Preview | Apply |
|---|---|---|
| Sync first | `dot up -n` | `dot up` |
| Skip Git sync | `dot up -n --no-git-sync` | `dot up --no-git-sync` |

To keep the checkout and overlay at the versions you reviewed, skip Git
sync for both commands. This doesn't prevent [CLI self-update](../reference/updates-and-removal.md#control-what-advances)
or package downloads.

Check the profile and overlay in the preview header. Review planned changes,
skips, and failures. On Arch, installing one missing package can upgrade
the system.

Remove only `-n` to apply. Keep any [task filters](#select-tasks) or
other options you used. Read the [summary](#read-the-summary) even on success.

### Select tasks

Use `-o` (`--only`) to include whole tasks. For example, to preview home
links and Git hooks:

```sh
dot -n -o symlinks,git-hooks
```

This covers **all active home links** and the hooks in this checkout.
If you only changed a link declaration, [check its source and preview
just the links](manage-home-links.md#add-a-home-link).

Use `-s` (`--skip`) to exclude tasks instead. For example,
`dot -n -s packages` previews everything except the native package task.
AUR packages, other installers, and [overlay scripts](../reference/previews-and-side-effects.md#dry-run-scope)
remain in scope. Review scripts first: previews can execute them.

### Include prerequisites

Selecting a task doesn't automatically select its prerequisites. If you
omit a required task, dotfiles warns and assumes it succeeded. To include
both required tasks and tasks that normally run first, inspect the
[expanded graph](../reference/task-reference.md#scheduling-model) before previewing:

```sh
dot graph up -o systemd --with-deps
dot -n -o systemd --with-deps
```

For systemd, expansion can add package installation, AUR setup, custom
recipe preparation, home links, and the launcher. For Git hooks, it can
add a repository sync. Check the [selection order](../reference/task-selection.md#selection-order)
if the graph includes work you didn't expect.

## Inspect your setup

If you haven't [saved a profile](profiles-and-categories.md#save-a-default-profile),
add `-p base` or `-p desktop` when listing tasks, viewing a graph, inspecting
a path, or [running unattended](../reference/automation-and-concurrency.md#unattended-runs).
Interactive updates, removals, and checks can prompt you and remember your answer.

### Discover tasks

The list groups tasks by command. Look under `up` for tasks that apply
settings, `rm` for those that remove integrations, and `check` for those
that validate configuration. The **Selector** column gives the name to
use on the command line to [narrow a run](#select-tasks).

```sh
dot list
dot list --all
dot graph up
```

The second command includes inactive tasks. The graph shows which tasks
wait for others. Neither view checks installed tools or predicts changes.
A listed task can still skip if a tool is missing. See
[Task discovery](../reference/task-discovery.md) for graph labels and
[Task catalog](../reference/task-reference.md) for what each task owns.

### Inspect a managed path

If you changed a file an application already reads through a home link,
reload the application instead of running another update. To check which
source is linked, give `dot why` the destination relative to your home
directory or as an absolute path:

```sh
dot why .config/git/config
```

Use the same profile and overlay as the update you're investigating.
**Source** is the file dotfiles wants to link, not necessarily the one
your app reads today. Check **Up** before editing.

| Up says | What to do |
|---|---|
| `already linked` | Edit the source. If Git ignores a setting, [check which value wins](../reference/git-config.md#check-which-value-wins). |
| `create managed link` | [Preview the Symlinks task](#select-tasks) to see every link it would create. |
| `blocked` | Read the reason. For an occupied destination, [back it up](manage-home-links.md#back-up-and-restore-a-file) before moving it aside. Repeat the lookup. |

An inactive declaration belongs to another profile or platform. For a
file inside a linked directory, try `dot why .config/nvim/init.vim` on
Linux. **Requested source** identifies the individual file. **Target**
identifies the whole directory link that update and removal act on.
On Linux you can also inspect a system file with
`dot why /etc/pacman.conf`. A lookup doesn't start tasks or write a
run log. See [Path lookup](../reference/path-lookup.md) for JSON
output and path resolution.

### Check configuration

Run `dot check` to validate declarations, source paths, and local APM
plugins in the checkout and active overlay. To find out whether packages,
links, or services are installed, preview the relevant update task instead.

Checks have no dry-run mode. They write a log and can save a prompted
profile choice or an explicit overlay. Review any skipped checks: if
Agent Package Manager is missing, your plugins haven't been validated.
See [Validation tasks](../reference/task-reference.md#validation-tasks)
to narrow a check or find out which sources it inspects.

## Understand a run

### Read the summary

Check the profile and mode in the header first. In a preview, look for
planned changes. After applying, check for skipped or blocked tasks even
if the command succeeded. Add `-v` to see unchanged tasks and the reasons
behind each decision.

The summary counts tasks, not files. For individual changes, read the
actions under the task or open its log. See [Console output](../reference/console-output.md)
for status symbols and totals. To stop a run, press Ctrl-C once and wait.
[Interrupting a run](../reference/automation-and-concurrency.md#interrupting-a-run)
doesn't undo earlier changes.

### Logs

**A preview gets its own log.** If you've run a check or another preview
since the update, find the run you want by time and outcome. Reading logs
doesn't create a new one.

| What to read | Command |
|---|---|
| Latest run with detailed diagnostics | `dot log -v` |
| Latest update attempt, excluding previews | `dot log -c up --mode apply` |
| Latest update preview | `dot log -c up --mode preview` |
| Recent updates, including previews | `dot log -l -c up` |
| All retained runs and their IDs | `dot log -l` |

### Find a failed update

Use the exact log command printed after the failure, or set `run_id`
to the **ID** from history. Unlike a row number, it still selects
the same run after a retry.

```sh
dot log --id "$run_id"
```

Check **Mode** in the history or look for `dry run` in the run header.
If a task was blocked, look for the prerequisite that failed. If the CLI
restarted or requested elevation, add `--tree` to the parent run's command
to include child logs. [Recover from a partial update](troubleshooting.md#recover-from-a-partial-update)
before retrying: earlier changes stay in place.

Check logs for private paths, settings, and tool output before sharing.
See the [log reference](../reference/run-logs.md) for task filters,
raw records, retention, and storage paths.

## Shell completions

Open a new Zsh or PowerShell session after installing completions. Pressing
Tab asks the current CLI which tasks apply to the checkout, profile, and
overlay on your command line. It won't prompt for or save a profile.

For managed shell startup files, prompts, and aliases beyond the CLI itself,
see [Shells](shells.md).
