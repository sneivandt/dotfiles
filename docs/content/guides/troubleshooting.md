---
title: Troubleshooting
description: Investigate a failed update, diagnose a skipped or blocked task, resolve link conflicts, and recover without repeating unrelated changes.
---

# Troubleshooting

**Start with the failed run, not another full update.** Earlier changes stay
applied, and a retry can sync repositories or repeat installs. If the CLI
printed a `dot log --id` command, [read that run](#read-the-failed-run)
before you retry. If the wrapper never started the CLI, match the terminal
error to [Startup problems](startup-problems.md) instead.

## Find the symptom

- **Startup:** [command missing or Graphviz runs](startup-problems.md#dot-is-missing-or-runs-graphviz),
  [download rejected](startup-problems.md#wrapper-download-fails), [CLI won't update](startup-problems.md#cli-does-not-self-update).
- **Configuration:** [wrong profile](#no-profile-selected), [overlay ignored](#overlay-is-ignored),
  [configuration won't load](#configuration-does-not-parse), [file conflict or edits ignored](#link-conflict-or-edits-have-no-effect).
- **Update:** [skipped or blocked task](#task-is-missing-or-skipped), [elevation unavailable](#elevation-is-unavailable),
  [partial update](#recover-from-a-partial-update), [checkout locked](#repository-is-locked), [Git sync failed](#repository-update-fails).
- **Installation:** [missing package](package-management.md#logs-and-troubleshooting),
  [Paru won't start](package-management.md#paru-cannot-build-or-start),
  [missing VS Code extension](visual-studio-code.md#extensions), [agent deployment failed](ai-agents.md#troubleshoot-deployment),
  [analyzer skipped](#analyzers-are-skipped).
- **Windows and WSL:** [symlink failed](windows-and-wsl.md#developer-mode-and-symlinks),
  [PowerShell profile won't load](windows-and-wsl.md#powershell-configuration),
  [WSL settings unchanged](windows-and-wsl.md#use-wsl).
- **Linux:** [service inactive](#service-changes-are-not-visible),
  [GNOME Keyring stays locked](arch-desktop.md#gnome-keyring-stays-locked).
- **Removal:** [settings remain or reinstallation fails](#removal-leaves-settings-behind).

## Read the failed run

Run these commands from the checkout with the launcher on PATH. If the
launcher might be the problem, use a trusted cached binary directly:
`./bin/dotfiles` on Linux or `.\bin\dotfiles.exe` on Windows. The wrapper
can download or build the CLI before you see any output.

If you still have the `dot log --id` command printed after the failure,
use it. Otherwise, find the run in history:

| What failed? | Show matching runs |
|---|---|
| An update, even if you've previewed a fix since | `dot log -l -c up --mode apply` |
| An update preview | `dot log -l -c up --mode preview` |
| A check, removal, or a run you're unsure about | `dot log -l` |

Match the time and outcome. Set `run_id` to the value from the `ID`
column, not the row number. The ID still picks out the same run after a
retry. Read the whole run first:

```sh
dot log --id "$run_id"
```

Check the profile, overlay, and task selection. If the header says
`dry run`, the planned changes weren't applied. For a blocked task,
start with the prerequisite named in the reason.

If the CLI restarted or delegated elevation, follow the `Parent` column
in the history back to the original run. Set `parent_id` to that ID and use
`dot log --id "$parent_id" --tree` to read the retained child logs too.
Once you know which task failed, set `run_id` to the ID of the run that
executed it and narrow the output, for example:

```sh
dot log --id "$run_id" --task symlinks -v
```

Without an ID, you get the newest run, which may be a later preview. Leave
off the task filter if configuration failed before any task started.

See the [Logs reference](../reference/run-logs.md) for raw/verbose
modes, missing output, and interrupted runs. If logging itself failed, check
disk space and permissions at the
[log location](../reference/run-logs.md#log-locations), and sanitize
private paths and tool output before sharing any excerpt.

## Recover from a partial update

There is no command to undo an update. Don't use removal as a rollback:
it [keeps current settings](remove-or-move-dotfiles.md) rather than restoring
your backups.

If the failure was an interrupted Git merge, follow
[Recover from an interrupted merge](../reference/repository.md#recover-from-an-interrupted-merge)
first; narrowing task filters will not bypass its recovery marker.

Separate the original failure from its consequences. In the
[failed run](#read-the-failed-run), look for these cases:

| What happened | Where to start |
|---|---|
| A task was blocked | Find the named prerequisite and fix its failure or skip first. |
| Several tasks failed | Check whether they depend on the same missing package, file, or permission. Tasks can finish out of order. |
| A task changed some items before failing | Inspect what actually changed. Don't assume the failed task left every item untouched. |

### Retry a missing systemd unit

If systemd reported a missing user unit, check the home link and package
results in the same run. The service task can run after either fails.
Restore a missing tracked source or [resolve the link conflict](#link-conflict-or-edits-have-no-effect)
before retrying. Keep the original profile and overlay.

On an already-configured machine, inspect the expanded selection, then
preview it without syncing the checkout:

```sh
dot graph up -o systemd --with-deps -s repo
dot -n -o systemd --with-deps --no-git-sync
```

Review the entire selection. It can include home links, the launcher, and
package installs. On Arch, installing a missing package can upgrade the
system. If the prerequisites are already in place, omit `--with-deps`
from both commands and preview again. To apply, repeat the preview
command without `-n`, keeping `--no-git-sync`.

After applying, repeat the focused preview: expect no further planned work
for the repaired task and no unresolved skips, blocks, or failures. A clean
focused retry says nothing about tasks it excluded. Preview a full update
after addressing other failures.

## Configuration

### No profile selected

From the checkout, compare a one-time selection with the saved default:

```sh
dot list -p base
git config --local --get dotfiles.profile
```

If the list works but Git prints nothing and exits with code 1, there's
no saved profile. [Save a default](profiles-and-categories.md#save-a-default-profile)
or pass a profile each time. Listing tasks, viewing a graph, inspecting
a path, and unattended runs won't prompt you.

If Git shows the right profile but the CLI doesn't, check `DOTFILES_PROFILE`.
It overrides the saved value. Use exactly `base` or `desktop`. Even stray
whitespace makes a value invalid rather than falling back to the next choice.

### Configuration does not parse

Start with the filename and full diagnostic message. Typical causes are a
missing required file, syntax error, wrong type, unknown key or category,
conflicting target declarations, unsafe path, or missing source file.

Configuration normally loads before task filtering. `--only symlinks` cannot
skip broken package TOML, even in an inactive category. If a **trusted
upstream already contains the fix**, a repository-only update is the
exception: preview `dot -n -o repo` with no
`--skip` filters. Apply only if you're ready for the checkout and its live
linked files to advance. This won't bypass an interrupted-merge marker.

Otherwise repair the reported file and retest with `dot check`. It does
not apply configuration, but writes a log and can save selections.
Configuration warnings also fail the check. See
[Configuration validation](../reference/configuration-files-and-paths.md#validation) and
[CLI validation](../development/testing.md#cli-validation).

### Overlay is ignored

To check a sibling overlay named `dotfiles-private` from your main checkout:

```sh
git config --local --get dotfiles.overlay
dot list --overlay ../dotfiles-private
```

Then verify:

1. The path points to the overlay root, not its `conf/` subdirectory.
2. No higher-priority `--overlay` flag or `DOTFILES_OVERLAY` value is overriding
   the saved path.
3. The overlay's section headers match your active categories.
4. Any replacement matches the base entry's resource key under the
   [merge rules](../reference/overlay-resolution.md#merge-rules) and sits in an active
   category.
5. Script tasks live in the overlay's `conf/scripts.toml` with paths relative
   to the overlay root.

An existing directory without overlay declarations can look like an empty
overlay; a missing path or non-directory produces an error. See
[Selection and persistence](../reference/overlay-resolution.md#selection-and-persistence) for
resolution order and linked-worktree rules.

### Link conflict or edits have no effect

Ask which source owns the home path. For example, with your usual profile
and overlay selected:

```sh
dot why .config/git/config
```

Read the **Source** and **Up** lines, not just the exit code.

- **Already linked:** edit the reported source, which may be in an overlay.
  Reload the app and check for overrides. For Git, [check the effective
  identity](security-and-trust.md#git-identity-and-push-urls) in the affected repository.
- **Conflict:** inspect the existing file, directory, or link. It might be
  a copy left by removal or a link to a previous checkout. [Back it up](manage-home-links.md#back-up-and-restore-a-file)
  before moving only that entry aside. [Preview the links](../reference/symlinks.md#preview-and-apply)
  again and confirm the intended source before applying.
- **Inactive or no declaration:** check the [profile and platform](profiles-and-categories.md).
  For a file inside a linked directory, check the owning link too. On Linux,
  `dot why .config/nvim/init.vim` identifies the `.config/nvim` link.

## Tasks and repository updates

### Task is missing or skipped

Check selection and dependencies before running more work (substituting your
task's selector for `systemd`):

```sh
dot list
dot graph up -o systemd
```

| What you see | What to check |
|---|---|
| Unknown selector | Copy the **Selector** column from `dot list`, not the label or a package ID. For example, use `repo`, not `Repository`. |
| Missing from the command | Look in the update, removal, or check group of `dot list --all` |
| `filtered` or `skipped` in the graph | Check both `--only` and `--skip` flags |
| Omitted prerequisite warning | Decide whether to include `--with-deps` |
| No normal result row | The task may already be current or inapplicable (`--verbose` shows unchanged tasks; logs also show inapplicable ones) |
| `requires …` or blocked | Resolve the named prerequisite first |
| Missing capability/tool | Install or enable that prerequisite deliberately |
| No active entries | Check your active profile and categories |

For a focused preview:

```sh
dot -n -o systemd -v
```

Always inspect the graph before adding `--with-deps`: it can bring in package
installation, Paru bootstrap, custom recipe prep, symlinks, and the launcher
rather than narrowing your retry.

### Repository is locked

Check the [lock path](../reference/state-and-storage.md#run-locks) in the
error. Another run can hold the same home or Git overlay even from a
different clone. Look for the owner PID, command and start time in the
message. The owner may be a restarted child after a CLI self-update.

Inspect the process or wait for it to finish. You can still list tasks and
read logs. **Never delete the lock file to force concurrent runs**: the
OS lock is held by the running process, and leftover owner text does not keep a
released lock active.

If a run appears stuck, follow
[Interrupting a run](../reference/automation-and-concurrency.md#interrupting-a-run), and check for
surviving child installers after any force quit before retrying.

### Repository update fails

Inspect the affected main or overlay checkout:

```sh
git status --short
git branch -vv
git remote -v
```

Check remote URLs for embedded tokens before sharing this output.

| Cause | Recovery |
|---|---|
| Tracked local changes | Keep the edits. Commit or stash work you want to keep before syncing, or deliberately use the current checkout without syncing. |
| Detached HEAD | Sync is inapplicable; check out your intended branch if appropriate |
| Missing upstream | Configure an upstream branch or intentionally stay on local state |
| Local/diverged commits | Reconcile the branch manually; dotfiles never resets or rebases |
| Authentication/network failure | Inspect the failing Git command and credentials |
| Fast-forward merge failure | Protect local content, including colliding untracked files |

Untracked files can still block a fast-forward even after readiness checks
pass, and a failed fast-forward stops the rest of the run. Git may write files
before advancing the branch (including files linked into your home), and if the
main repo advanced before the overlay failed, the main repo stays at the new
commit. A recovery marker in either checkout blocks all subsequent updates
and removals, including previews and retries of individual tasks.

Follow [Recover from an interrupted merge](../reference/repository.md#recover-from-an-interrupted-merge)
before clearing the marker. If the launcher itself is broken, use Git directly
or a verified cached binary instead of bootstrapping from the damaged checkout.
If Git reports `index.lock`, leave it alone unless you've confirmed it is
orphaned; it is Git's own lock, not the dotfiles recovery marker.

Use `--no-git-sync` when you want to apply an unmarked checkout without
syncing (it doesn't discard edits or disable other network tasks). Seeing
"Repository synced · reloading configuration" is normal: dotfiles reloads the
updated configuration and rebuilds the remaining task graph in the same run.
If an error follows that notice, the sync has already happened. Fix invalid
declarations and run `dot check`, or use `dot list --all` to find the current
selectors if the sync removed a task you explicitly requested. Preview the
remaining work with `--no-git-sync` before retrying it.

### Elevation is unavailable

| Reason | Meaning |
|---|---|
| `elevation declined` | Windows UAC prompt was cancelled |
| `elevation unavailable in a non-interactive session` | No interactive UAC prompt path is available |
| `sudo credentials unavailable` | Linux couldn't find sudo or get authorization |
| `sudo credentials unavailable in a non-interactive session` | No usable cached or passwordless sudo authorization |
| `blocked by incomplete dependency: <task>` / `blocked by failed dependency: <task>` | A blocking prerequisite did not complete or failed |
| `ran in elevated session` | Work ran in the elevated child; inspect the linked child log |

Windows delegates only selected machine tasks, and Linux primes sudo for
privileged commands; neither requires running the entire session elevated.
Independent tasks continue normally, though `--fail-on-skip` and CI turn
privilege skips into command failures.

Restore authorization for the affected scope and retry rather than relaxing
policy or adding passwordless sudo rules just to silence an error. Note that
[WinGet installer refusals](windows-and-wsl.md#packages) count as failed
package items rather than skips.

### Analyzers are skipped

`dot check` runs [four validation tasks](../reference/task-reference.md#validation-tasks),
not the repository's script linters. If plugin validation skips, check that
APM is on PATH. Use `--fail-on-skip` to require that check to run.

For a missing linter or module in `tests/check.py`, see
[Analyzer prerequisites](../development/testing.md#analyzer-prerequisites).
That runner uses `--strict`, not `--fail-on-skip`. Open a new shell if
PATH changed and rerun the affected stage.

## Service changes are not visible

Confirm whether the unit is user-scoped or system-scoped (bare names default to
user scope). For example, to inspect Quickshell:

```sh
systemctl --user status quickshell.service
journalctl --user -u quickshell.service -b
```

Replace `quickshell.service` with your unit, and omit `--user` for system
units. The journal command shows logs from the current boot (press `q` to quit
the pager). Verify that required packages, linked unit files, and helper
scripts are present; ordering after those tasks doesn't guarantee every
unrelated failure in them blocked the service task.

When no systemd user manager is running (such as during Arch chroot
provisioning), dotfiles enables user units offline without starting them; log
in normally to verify runtime behavior. Inside WSL, systemd must be running or
degraded before unit management applies.

To inspect VS Code extension installation deferred during Arch chroot setup:

```sh
journalctl --user -u dotfiles-first-login.service -b
```

Avoid restarting your entire desktop as a first troubleshooting step. See
[Session and services](arch-desktop.md#session-and-services) for how desktop
units are wired.

## Removal leaves settings behind

Removal replaces managed home links with copies of their current sources,
not the files you had before setup. It also deletes matching Git hooks and
launchers and runs active overlay removal scripts. Packages and settings
stay in place.

If a link **still points into the checkout**, inspect it with
[dot why](everyday-commands.md#inspect-a-managed-path) using the original
profile and overlay. Removal uses today's declarations, not a record of
what was installed. Restore missing declarations or sources before
[previewing removal again](remove-or-move-dotfiles.md).

If **reinstallation reports a conflict**, compare the standalone copy
with the intended source. Save any edits, move just that copy aside, and
preview the links again. Don't delete the checkout or overlay while any
links still depend on it.
