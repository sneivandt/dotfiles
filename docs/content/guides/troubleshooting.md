---
title: Troubleshooting
description: Diagnose failed or skipped tasks, bootstrap and package problems, configuration errors, and platform-specific symptoms.
---

# Troubleshooting

**Start with the failed run, not another full update.** Earlier changes stay
applied, and a retry can sync repositories or repeat installs. If the CLI
printed a `dot log --id` command, [read that run](#read-the-failed-run)
before you retry. If the wrapper never started the CLI, use the terminal
error instead.

## Find the symptom

| Where did it go wrong? | Symptom |
|---|---|
| Startup | [Command not found or Graphviz runs](#dot-is-missing-or-runs-graphviz), [download rejected](#wrapper-download-fails), [CLI won't self-update](#cli-does-not-self-update), [Cargo build fails](#cargo-build-fails) |
| Configuration | [Wrong or missing profile](#no-profile-selected), [overlay ignored](#overlay-is-ignored), [configuration won't load](#configuration-does-not-parse) |
| Update | [Missing, skipped, or blocked task](#task-is-missing-or-skipped), [elevation unavailable](#elevation-is-unavailable), [partial update](#recover-from-a-partial-update) |
| Repository | [Checkout locked](#repository-is-locked), [sync failed](#repository-update-fails) |
| Home files | [Link conflict or edits have no effect](#link-conflict-or-edits-have-no-effect), [Windows symlink fails](#windows-symlink-fails) |
| Packages and tools | [Package missing](#packages-do-not-install), [Paru won't build or start](#paru-cannot-build-or-start), [VS Code extension missing](visual-studio-code.md#extensions), [agent deployment fails](#agent-deployment-fails), [analyzer skipped](#analyzers-are-skipped) |
| Windows and WSL | [PowerShell profile won't load](#powershell-profile-does-not-load), [WSL settings unchanged](#wsl-settings-are-unchanged) |
| Linux session | [Service inactive](#service-changes-are-not-visible), [GNOME Keyring stays locked](#gnome-keyring-stays-locked) |
| Removal | [Settings remain after removal](#removal-leaves-settings-behind) |

## Read the failed run

Run these commands from the checkout with the launcher on PATH. If the
launcher might be the problem, use a trusted cached binary directly:
`./bin/dotfiles` on Linux or `.\bin\dotfiles.exe` on Windows. The wrapper
can download or build the CLI before you see any output.

If you didn't save the run ID, use `dot log -l` or narrow the
history to updates with `dot log -l -c up`. Match the
time and outcome, then set `run_id` to the value from the
`ID` column, not the row number. Read the whole run first:

```sh
dot log --id "$run_id"
```

Update history includes previews. Look for `dry run` in the log header
and check the profile, overlay, and task selection. For a blocked task,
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

See the [Logs reference](../reference/cli-reference.md#logs) for raw/verbose
modes, missing output, and interrupted runs. If logging itself failed, check
disk space and permissions at the
[log location](../reference/cli-reference.md#log-locations), and sanitize
private paths and tool output before sharing any excerpt.

## Recover from a partial update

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
after addressing other failures. Removal won't undo a partial update.

## Startup and configuration

### Dot is missing or runs Graphviz

Both programs use the name `dot`. Check which one your shell finds, then
ask the installed launcher for its version **by path**. Even a version
check can download a missing CLI through the checkout's wrapper.

<PlatformCommands>
<template #linux>

```sh
command -v dot
~/.local/bin/dot --version
```

</template>
<template #windows>

```powershell
Get-Command dot -All
& "$HOME\.local\bin\dot.cmd" --version
```

</template>
</PlatformCommands>

- **The direct path prints a version starting with `dotfiles`:** the
  launcher works. Open a new login shell and check [PATH](../reference/path.md)
  if the command is still missing. If Graphviz comes first, use the full
  path to choose between them. The `dotfiles` shell alias can resolve to
  the same `dot` command.
- **The launcher is missing or calls the wrong checkout:** from the
  intended checkout, [preview Launcher and PATH together](../reference/launcher.md#preview-and-apply).
  If you moved the checkout, [repair the other links too](everyday-commands.md#move-a-checkout).
- **The wrapper starts but rejects a download:** check the error below
  before changing PATH or reinstalling the launcher.

### Wrapper download fails

| Error | Check |
|---|---|
| Cannot resolve a release repository | The checkout's GitHub `origin` or configured release publisher |
| Latest release/download unavailable | DNS, proxy, HTTPS access, rate limits, and whether that publisher has releases |
| Unsupported architecture | Published assets support Linux x86-64/AArch64 and Windows x86-64 |
| Missing checksum or checksum mismatch | The matching release asset/checksum file; never execute a failed download |
| Provenance verification failed | GitHub CLI, authentication, network access, and the verification error |
| Binary cannot execute | OS/architecture, Linux executable permission, and local file-access policy |

Forks never silently fall back to upstream binaries. If your fork has no
releases, configure an explicit publisher or build from source following
[Using a fork](quickstart.md#using-a-fork).

If the wrapper reports `gh not found`, it stops without installing the
download. Install GitHub CLI and retry, or
[build from your reviewed checkout](../development/contributing.md#source-builds).
If GitHub CLI is already installed, verify it can access the release repository.
A valid checksum does not replace
[build provenance verification](security-and-trust.md#build-provenance-verification),
so do not disable provenance checks to clear an unexplained error.

Wrappers clean up failed downloads automatically. Never delete the checkout or
wipe `bin/`; if you must move one stale binary aside, confirm no run is using
it first.

### CLI does not self-update

Check which binary you're running. Only a release binary in the selected
checkout's `bin/` directory checks for new versions, and only during updates
and removals. It keeps its original publisher even if you change the Git
remote or wrapper settings.

A preview reports new versions without installing them. Release metadata
can be up to ten minutes old. If you see no check at all, look for
`DOTFILES_SKIP_SELF_UPDATE=1`. See [CLI self-update](../reference/cli-reference.md#cli-self-update).

A release lookup failure lets the current CLI continue; a download or
verification failure stops the run. If self-update was interrupted, wait for
any active run to finish, then run the checkout wrapper with `--version` so it
can recover a working binary offline. Each recovery probe allows 30 seconds
for a successful `--version` response with a single line such as
`dotfiles v2026.01.01-1`. The shell wrapper uses GNU `timeout` from coreutils.
If the installed binary fails this check, the wrapper tries the backup.
If both fail, keep both files and inspect `bin/` before retrying.

Release discovery checks `GH_TOKEN`, then `GITHUB_TOKEN`, then an unattended
saved GitHub CLI login. Fix or unset an expired explicit token (denied credentials
never fall back anonymously), or wait out IP rate limits / run `gh auth login`.
For Linux desktop keyring credentials, see
[Build provenance verification](security-and-trust.md#build-provenance-verification).

### Cargo build fails

Check the [build prerequisites](../development/contributing.md) and read the
first compiler or linker error rather than only the wrapper's final status.

Run the [source-build command](../development/contributing.md#source-builds) to
compile and verify the binary version without applying configuration. Avoid
copying an old binary into `bin/` to mask a build error.

### No profile selected

From the checkout, compare a one-time selection with the saved default:

```sh
dot list -p base
git config --local --get dotfiles.profile
```

If the list works but Git prints nothing and exits with code 1, there's
no saved profile. [Save a default](profiles-and-categories.md#resolution-priority)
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
[Configuration validation](configuration-basics.md#validation) and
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
   [merge rules](private-overlays.md#merge-rules) and sits in an active
   category.
5. Script tasks live in the overlay's `conf/scripts.toml` with paths relative
   to the overlay root.

An existing directory without overlay declarations can look like an empty
overlay; a missing path or non-directory produces an error. See
[Selection and persistence](private-overlays.md#selection-and-persistence) for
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
  identity](git.md) in the affected repository.
- **Conflict:** inspect the existing file, directory, or link. It might be
  a copy left by removal or a link to a previous checkout. [Back it up](quickstart.md#back-up-and-restore-a-file)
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

Updates, removals, and checks lock the main checkout, any active Git overlay,
and your home directory, even during previews. Linked worktrees
share an account-local lock, and separate clones targeting the same home share
`~/.local/state/dotfiles/home-run.lock` (Linux) or
`~/AppData/Local/dotfiles/home-run.lock` (Windows). The lock error prints the
lock path and, when available, the owner PID, command, and start time (which
may belong to a restarted child after a CLI self-update).

Inspect the process or wait for it to finish. You can still list tasks and
read logs. **Never delete the lock file to force concurrent runs**: the
OS lock is held by the running process, and leftover owner text does not keep a
released lock active.

If a run appears stuck, follow
[Interrupting a run](everyday-commands.md#interrupting-a-run), and check for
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

## Packages and tools

### Packages do not install

First check whether the failure is in Packages, Paru, or AUR packages.
The native package task below uses pacman on Arch and WinGet on Windows.
Other Linux distributions need manual installation. AUR packages require
a working Paru installation on Arch.

```sh
dot -n -o packages -v
```

If querying installed packages fails, fix the package-manager error before
retrying (dotfiles never treats a failed query as an empty machine). Check the
exact package ID, active category, and elevation status.

Remember that `--only packages` excludes AUR entries, and `--only aur`
assumes its prerequisites are already met unless you pass `--with-deps`. For
custom Arch recipe or pin errors, see
[Package management troubleshooting](package-management.md#logs-and-troubleshooting).

**Installing missing Arch packages can upgrade the entire system** via
`pacman -Syu --needed --noconfirm`, so avoid running apply just as a quick test.
For Windows scope, UAC, and policy failures, see
[Windows packages](windows-and-wsl.md#packages).

### Paru cannot build or start

Run these read-only checks to tell a missing package, broken binary, and
incomplete Rust toolchain apart:

```sh
pacman -Q paru
/usr/bin/paru --version
cargo --version
```

Building Paru requires Git, makepkg, sudo, and a working Cargo installation.
If the last command fails even though your shell finds Cargo, check that
rustup has an active toolchain.

Install complete Arch build prerequisites through a full system upgrade, or
configure your intended rustup toolchain. Never attempt partial library
upgrades.

A missing `libalpm.so.*` error means Paru needs a rebuild against the updated
system libraries. Dotfiles detects a broken helper, rebuilds it, and verifies
the rebuilt binary. Inside an Arch chroot, make sure you inspect and repair the
target root rather than the live ISO environment.

### Agent deployment fails

```sh
dot -n -o apm -v
```

Verify that your selected fragments exist, APM is on PATH, and any reported
authentication issue is resolved. Check the dependency graph before adding
`--with-deps`. Edit tracked fragments and plugins rather than generated
manifests or deployed files; see
[Troubleshoot deployment](ai-agents.md#troubleshoot-deployment) for
merge, preview, and integration checks.

### Analyzers are skipped

`dot check` runs [four validation tasks](../reference/task-reference.md#validation-tasks),
not the repository's script linters. If plugin validation skips, check that
APM is on PATH. Use `--fail-on-skip` to require that check to run.

For a missing linter or module in `tests/check.py`, see
[Analyzer prerequisites](../development/testing.md#analyzer-prerequisites).
That runner uses `--strict`, not `--fail-on-skip`. Open a new shell if
PATH changed and rerun the affected stage.

## Platform settings

### Windows symlink fails

Separate permission, conflict, and Git checkout issues before changing files:

- Enable Developer Mode, then retry file links from your normal user's
  terminal (home links are never UAC-delegated; directory links can fall back
  to junctions).
- Inspect the destination and proposed source first. Back up an existing file
  or directory before moving it aside; for an obsolete link or junction, move
  only the link, not the contents it points to.
- Repair plain-text Git symlink placeholders in the source checkout, since
  turning on Developer Mode later won't convert already-checked-out text stubs.

See [Developer Mode and symlinks](windows-and-wsl.md#developer-mode-and-symlinks)
for inspection commands and a preview that includes Developer Mode.

### PowerShell profile does not load

Inspect the profile path inside the exact PowerShell edition and terminal host
that isn't loading it:

```powershell
$PROFILE.CurrentUserCurrentHost
Test-Path -LiteralPath $PROFILE.CurrentUserCurrentHost
Get-ExecutionPolicy -List
```

Compare that path against the
[managed profile destinations](windows-and-wsl.md#powershell-configuration),
noting that OneDrive-redirected Documents folders and hosts like VS Code can
differ. Also check whether the shell launched with `-NoProfile` and read any
startup error (an existing file alone doesn't prove it executed).

If execution policy blocks the profile or wrapper, follow your organization's
policy and PowerShell's error message rather than relaxing machine-wide policy.
Adjust any mismatched destination in `conf/symlinks.toml`, preview the links,
and edit preferences in the tracked profile source rather than a copy.

### Service changes are not visible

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

### GNOME Keyring stays locked

The PAM fragments that unlock GNOME Keyring belong to `arch-desktop`. Preview
them with:

```sh
dot -n -o system-files -v
```

Because `system-files` can cover other `/etc` files as well, review the full
preview before applying, and avoid hand-editing unrelated PAM rules.

After applying, save your work, log completely out of your TTY session, and log
back in (restarting Hyprland alone won't re-run PAM login). Verify unlock
status with:

```sh
busctl --user get-property \
  org.freedesktop.secrets \
  /org/freedesktop/secrets/collection/login \
  org.freedesktop.Secret.Collection Locked
```

`b false` confirms the keyring is unlocked. If the keyring password doesn't
match your login password, update it in the keyring settings; passwordless
autologin supplies no password for PAM to unlock the keyring.

### WSL settings are unchanged

Check which file controls the setting:

- **Networking or memory across WSL 2 distributions:** inspect `.wslconfig`
  in your Windows home. The Symlinks task on Windows links this file.
- **Systemd or Windows PATH imports:** inspect `/etc/wsl.conf` inside the
  affected distribution. The System files task on Linux merges this file.

Save work across every running distribution, then restart WSL from Windows:

```powershell
wsl --shutdown
```

This shuts down **all running WSL distributions and their processes**, not just
one. Reopen your distribution afterward; see [WSL setup](windows-and-wsl.md#wsl).

## Removal leaves settings behind

Removal replaces managed home links with copies of their current sources,
not the files you had before setup. It also deletes matching Git hooks and
launchers and runs active overlay removal scripts. Packages and settings
stay in place.

If a link **still points into the checkout**, inspect it with
[dot why](everyday-commands.md#inspect-a-managed-path) using the original
profile and overlay. Removal uses today's declarations, not a record of
what was installed. Restore missing declarations or sources before
[previewing removal again](everyday-commands.md#remove-integrations).

If **reinstallation reports a conflict**, compare the standalone copy
with the intended source. Save any edits, move just that copy aside, and
preview the links again. Don't delete the checkout or overlay while any
links still depend on it.
