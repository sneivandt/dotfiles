---
title: Troubleshooting
description: Diagnose failed or skipped tasks, bootstrap and package problems, configuration errors, and platform-specific symptoms.
---

# Troubleshooting

**Start with the failed run, not another full update.** Earlier changes stay
applied, and a retry can sync repositories or repeat external installs. If the
CLI printed a `dotfiles log --id` command, copy it before you retry. If the
wrapper never started the CLI, use the terminal error instead.

The commands below assume you are in your checkout with `dotfiles` on `PATH`.
If the launcher itself is in doubt, call `./bin/dotfiles` or
`.\bin\dotfiles.exe` directly only after confirming you trust that cached
binary, since running a wrapper can download or build the CLI before printing
output.

## Find the symptom

| Symptom | Check first |
|---|---|
| [Download rejected](#wrapper-download-fails) | Terminal error and release publisher |
| [Wrong profile](#no-profile-selected) or [missing overlay](#overlay-is-ignored) | Flags, environment, then local Git settings |
| [Link conflict](../reference/symlinks.md#preview-and-apply) or [Windows link failure](#windows-symlink-fails) | Existing destination and proposed source |
| [Missing, skipped, or blocked task](#task-is-missing-or-skipped) | Reason in the log and selected graph |
| [Repository locked](#repository-is-locked) | Lock path and owner process |
| [Repository sync failed](#repository-update-fails) | Branch, upstream, and recovery marker |
| [Package missing](#packages-do-not-install) | Exact package ID and provider diagnostics |
| [Partial update](#recover-from-a-partial-update) | Original run ID and linked child logs |
| [Service inactive](#service-changes-are-not-visible) | User or system scope, enablement, and runtime state |
| [WSL settings unchanged](#wsl-settings-are-unchanged) | Windows host or Linux distribution |
| [Settings remain after removal](#removal-leaves-settings-behind) | What the task owns and what it leaves behind |

## Read the failed run

If you didn't save the run ID, find it with `dotfiles log --list`. Replace
`<run-id>` below with that ID. Read the whole run first:

```text
dotfiles log --id <run-id>
```

Check the profile, overlay, and task selection. For a `BLOCKED` row, start
with the prerequisite named in the reason. If the CLI restarted or delegated
elevation, run `dotfiles log --id <run-id> --tree` with the parent ID to
read the retained child logs too. Once you know which task failed, narrow
the output using the ID of the run that executed it, for example:

```text
dotfiles log --id <run-id> --task symlinks --verbose
```

Without `--id`, you get the newest run, which may be a later preview. Leave
off `--task` if configuration failed before any task started.

See the [Logs reference](../reference/cli-reference.md#logs) for raw/verbose
modes, missing output, and interrupted runs. If logging itself failed, check
disk space and permissions at the
[log location](../reference/cli-reference.md#log-locations), and sanitize
private paths and tool output before sharing any excerpt.

## Recover from a partial update

If the failure was an interrupted Git merge, follow
[Recover from an interrupted merge](../reference/repository.md#recover-from-an-interrupted-merge)
first; narrowing task filters will not bypass its recovery marker.

If `systemd` reported a missing user unit, check the `symlinks` and package
results in the same run. `systemd` waits for those tasks but can still run
after they fail. Restore a missing tracked source or resolve a link conflict
before retrying. Keep the original profile and overlay.

On an already-configured machine, inspect the expanded selection, then
preview it without syncing the checkout:

```sh
dotfiles list --graph update --only systemd --with-deps --skip repo
dotfiles update --no-repo-update --only systemd --with-deps --dry-run
```

Because `--with-deps` can pull in package installation or other setup tasks,
review the entire preview before dropping `--dry-run`. Omit `--with-deps`
from both commands when prerequisites are already satisfied.

After applying, repeat the focused preview: expect no further planned work
for the repaired task and no unresolved skips, blocks, or failures. A clean
focused retry says nothing about tasks it excluded. Preview a full update
after addressing other failures; don't use `remove` as a reset.

## Startup and configuration

### Wrapper download fails

| Error | Check |
|---|---|
| Cannot resolve a release repository | The checkout's GitHub `origin` or configured release publisher |
| Latest release/download unavailable | DNS, proxy, HTTPS access, rate limits, and whether that publisher has releases |
| Unsupported architecture | Published assets support Linux x86-64/AArch64 and Windows x86-64 |
| Missing checksum or checksum mismatch | The matching release asset/checksum file; never execute a failed download |
| Provenance verification failed | `gh`, authentication, network access, and the verification error |
| Binary cannot execute | OS/architecture, Linux executable permission, and local file-access policy |

Forks never silently fall back to upstream binaries. If your fork has no
releases, configure an explicit publisher or build from source following
[Using a fork](getting-started.md#using-a-fork).

If the wrapper reports `gh not found`, it stops without installing the
download. Install GitHub CLI and retry, or
[build from your reviewed checkout](../development/contributing.md#source-builds).
If `gh` is already installed, verify it can access the release repository.
A valid checksum does not replace
[build provenance verification](security-and-trust.md#build-provenance-verification),
so do not disable provenance checks to clear an unexplained error.

Wrappers clean up failed downloads automatically. Never delete the checkout or
wipe `bin/`; if you must move one stale binary aside, confirm no run is using
it first.

### CLI does not self-update

Only `update` and `remove` check for a release, and only from a release binary
in the selected checkout's `bin/`. Its publisher is embedded (changing `origin`
or `DOTFILES_RELEASE_REPO` does not retarget it), `DOTFILES_SKIP_SELF_UPDATE=1`
disables checks, `--dry-run` only reports available updates, and metadata is
cached for ten minutes. See
[CLI self-update](../reference/cli-reference.md#cli-self-update) for the exact
rules.

A release lookup failure lets the current CLI continue; a download or
verification failure stops the run. If self-update was interrupted, wait for
any active run to finish, then run the checkout wrapper with `--version` so it
can recover a working binary offline. Each recovery probe allows 30 seconds
for a successful `--version` response with a single line such as
`dotfiles v2026.01.01-1`. The shell wrapper uses GNU `timeout` from coreutils.
If the installed binary fails this check, the wrapper tries the backup.
If both fail, keep both files and inspect `bin/` before retrying.

Release discovery checks `GH_TOKEN`, then `GITHUB_TOKEN`, then an unattended
saved `gh` login. Fix or unset an expired explicit token (denied credentials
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

```bash
dotfiles list --profile base
git config --local --get dotfiles.profile
```

Profiles must be exactly `base` or `desktop` (invalid values, including stray
whitespace, fail instead of falling back). `DOTFILES_PROFILE` overrides the
saved Git setting, and `--profile` overrides both for one run without saving.
`list`, `explain`, and unattended runs (non-TTY stdin, JSON Lines, or `CI`)
never prompt for a profile. See [Resolution priority](profiles-and-categories.md#resolution-priority).

### Configuration does not parse

Start with the filename and full diagnostic message. Typical causes are a
missing required file, syntax error, wrong type, unknown key or category,
conflicting target declarations, unsafe path, or missing source file.

Configuration normally loads before task filtering. `--only symlinks` cannot
skip broken package TOML, even in an inactive category. If a **trusted
upstream already contains the fix**, a repository-only update is the
exception: preview `dotfiles update --only repo --dry-run` with no
`--skip` filters. Apply only if you're ready for the checkout and its live
linked files to advance. This won't bypass an interrupted-merge marker.

Otherwise repair the reported file and retest with `dotfiles check`. It does
not apply configuration, but writes a log and can save selections.
`diagnostics` fails on warnings too. See
[Configuration validation](configuration-basics.md#validation) and
[CLI validation](../development/testing.md#cli-validation).

### Overlay is ignored

To check a sibling overlay named `dotfiles-private` from your main checkout:

```bash
git config --local --get dotfiles.overlay
dotfiles list --overlay ../dotfiles-private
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

## Tasks and repository updates

### Task is missing or skipped

Check selection and dependencies before running more work (substituting your
task's selector for `systemd`):

```bash
dotfiles list
dotfiles list --graph update --only systemd
```

| What you see | What to check |
|---|---|
| Unknown selector | Use an exact selector or full label from `dotfiles list`, not a substring or package ID |
| Missing from the command | Check the right command group (`update`, `remove`, or `check`); try `dotfiles list --all` |
| `filtered` or `skipped` in the graph | Check both `--only` and `--skip` flags |
| Omitted prerequisite warning | Decide whether to include `--with-deps` |
| No normal result row | The task may already be current or inapplicable (`--verbose` shows unchanged tasks; logs also show inapplicable ones) |
| `requires …` or blocked | Resolve the named prerequisite first |
| Missing capability/tool | Install or enable that prerequisite deliberately |
| No active entries | Check your active profile and categories |

For a focused preview:

```bash
dotfiles update --only systemd --dry-run --verbose
```

Always inspect the graph before adding `--with-deps`: it can bring in package
installation, Paru bootstrap, custom recipe prep, symlinks, and the launcher
rather than narrowing your retry.

### Repository is locked

`update`, `remove`, and `check` acquire locks on the main checkout, any active
Git overlay, and your home directory (even during previews). Linked worktrees
share an account-local lock, and separate clones targeting the same home share
`~/.local/state/dotfiles/home-run.lock` (Linux) or
`~/AppData/Local/dotfiles/home-run.lock` (Windows). The lock error prints the
lock path and, when available, the owner PID, command, and start time (which
may belong to a restarted child after a CLI self-update).

Wait for the owning process to finish or inspect it; `list` and `log` still
work while locked. **Never delete the lock file to force concurrent runs**: the
OS lock is held by the running process, and leftover owner text does not keep a
released lock active.

If a run appears stuck, follow
[Interrupting a run](commands-and-usage.md#interrupting-a-run), and check for
surviving child installers after any force quit before retrying.

### Repository update fails

Inspect the affected main or overlay checkout:

```bash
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
commit. A recovery marker in either checkout blocks all subsequent `update` and
`remove` runs, including previews and `--only` retries.

Follow [Recover from an interrupted merge](../reference/repository.md#recover-from-an-interrupted-merge)
before clearing the marker. If the launcher itself is broken, use Git directly
or a verified cached binary instead of bootstrapping from the damaged checkout.
If Git reports `index.lock`, leave it alone unless you've confirmed it is
orphaned; it is Git's own lock, not the dotfiles recovery marker.

Use `--no-repo-update` when you want to apply an unmarked checkout without
syncing (it doesn't discard edits or disable other network tasks). Seeing
"Repository synced · reloading configuration" is normal: dotfiles reloads the
updated configuration and rebuilds the remaining task graph in the same run.

### Elevation is unavailable

| Reason | Meaning |
|---|---|
| `elevation declined` | Windows UAC prompt was cancelled |
| `elevation unavailable in a non-interactive session` | No interactive UAC prompt path is available |
| `sudo credentials unavailable` | Linux `sudo` was missing, denied, or could not be primed |
| `sudo credentials unavailable in a non-interactive session` | No usable cached or passwordless `sudo` authorization |
| `blocked by incomplete dependency: <task>` / `blocked by failed dependency: <task>` | A blocking prerequisite did not complete or failed |
| `ran in elevated session` | Work ran in the elevated child; inspect the linked child log |

Windows delegates only selected machine tasks, and Linux primes `sudo` for
privileged commands; neither requires running the entire session elevated.
Independent tasks continue normally, though `--fail-on-skip` and CI turn
privilege skips into command failures.

Restore authorization for the affected scope and retry rather than relaxing
policy or adding passwordless `sudo` rules just to silence an error. Note that
[WinGet installer refusals](windows-and-wsl.md#packages) count as failed
package items rather than skips.

## Packages and tools

### Packages do not install

First identify which task failed: `packages`, `paru`, or `aur`. Native
Linux packages require pacman (there is no `apt` or `dnf` provider), Windows
uses WinGet, and AUR packages require Arch with a healthy Paru helper.

```bash
dotfiles update --only packages --dry-run --verbose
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

```bash
pacman -Q paru
/usr/bin/paru --version
cargo --version
```

Bootstrapping Paru requires Git, `makepkg`, `sudo`, and a working `cargo` (a
`rustup` shim with no active toolchain can exist on `PATH` and still fail
`cargo --version`).

Install complete Arch build prerequisites through a full system upgrade, or
configure your intended `rustup` toolchain; never attempt partial library
upgrades.

A missing `libalpm.so.*` error means Paru needs a rebuild against the updated
system libraries. Dotfiles detects a broken helper, rebuilds it, and verifies
the rebuilt binary. Inside an Arch chroot, make sure you inspect and repair the
target root rather than the live ISO environment.

### Agent deployment fails

```bash
dotfiles update --only apm --dry-run --verbose
```

Verify that your selected fragments exist, `apm` is on `PATH`, and any reported
authentication issue is resolved. Check the dependency graph before adding
`--with-deps`. Edit tracked fragments and plugins rather than generated
manifests or deployed files; see
[Troubleshoot deployment](agent-configuration.md#troubleshoot-deployment) for
merge, preview, and integration checks.

### Analyzers are skipped

`dotfiles check` runs [four validation tasks](../reference/task-reference.md#validation-tasks),
not the repository's script linters. If `apm-plugins` skips, check that `apm`
is on `PATH`. Use `--fail-on-skip` to require that check to run.

For a missing linter or module in `tests/check.py`, see
[Analyzer prerequisites](../development/testing.md#analyzer-prerequisites).
That runner uses `--strict`, not `--fail-on-skip`. Open a new shell if
`PATH` changed and rerun the affected stage.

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
Adjust any mismatched destination in `conf/symlinks.toml`, preview `symlinks`,
and edit preferences in the tracked profile source rather than a copy.

### Service changes are not visible

Confirm whether the unit is user-scoped or system-scoped (bare names default to
user scope). For example, to inspect Quickshell:

```bash
systemctl --user status quickshell.service
journalctl --user -u quickshell.service -b
```

Replace `quickshell.service` with your unit, and omit `--user` for system
units. The journal command shows logs from the current boot (press `q` to quit
the pager). Verify that required packages, linked unit files, and helper
scripts are present; ordering after those tasks doesn't guarantee every
unrelated failure in them blocked `systemd`.

When no systemd user manager is running (such as during Arch chroot
provisioning), dotfiles enables user units offline without starting them; log
in normally to verify runtime behavior. Inside WSL, systemd must be running or
degraded before unit management applies.

To inspect VS Code extension installation deferred during Arch chroot setup:

```bash
journalctl --user -u dotfiles-first-login.service -b
```

Avoid restarting your entire desktop as a first troubleshooting step. See
[Session and services](arch-desktop.md#session-and-services) for how desktop
units are wired.

### GNOME Keyring stays locked

The PAM fragments that unlock GNOME Keyring belong to `arch-desktop`. Preview
them with:

```bash
dotfiles update --only system-files --dry-run --verbose
```

Because `system-files` can cover other `/etc` files as well, review the full
preview before applying, and avoid hand-editing unrelated PAM rules.

After applying, save your work, log completely out of your TTY session, and log
back in (restarting Hyprland alone won't re-run PAM login). Verify unlock
status with:

```bash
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
  in your Windows home. The Windows `symlinks` task links this file.
- **Systemd or Windows PATH imports:** inspect `/etc/wsl.conf` inside the
  affected distribution. Its Linux `system-files` task merges this file.

Save work across every running distribution, then restart WSL from Windows:

```powershell
wsl --shutdown
```

This shuts down **all running WSL distributions and their processes**, not just
one. Reopen your distribution afterward; see [WSL setup](windows-and-wsl.md#wsl).

## Removal leaves settings behind

That behavior is intentional. `dotfiles remove` materializes selected home
symlinks into ordinary files, removes matching managed Git hooks and launchers,
and runs active overlay removal scripts; it does not restore a pre-install
snapshot or uninstall packages and settings.

Run `remove` with your original profile and overlay while the checkout is still
present, and remember that materialized files hold the current checkout's
content rather than pre-dotfiles originals. See
[Remove integrations](commands-and-usage.md#remove-integrations) for the full
breakdown of what stays behind.
