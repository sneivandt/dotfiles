---
title: Systemd units
description: Enable, start, disable, or stop systemd user and system services, timers, and sockets while distinguishing running state from boot or login activation.
---

# Systemd units

This task controls whether systemd services, timers, and other units run
now and whether they're enabled for future sessions. Choose user scope
for your account or system scope for the whole machine. The task doesn't
edit the unit files themselves.

| Task detail | Value |
|---|---|
| Selector | `systemd` |
| Commands | `up` |
| Availability | Supported systemd platform with configured units, outside CI |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Symlinks](symlinks.md); [Packages](packages.md) and [AUR packages](aur-packages.md) (conditional); [Launcher](launcher.md) (first-login unit) |
| Implementation | [system/systemd_units.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/systemd_units.rs) |

## What it does

Enabling a unit connects it to a future boot or login. Starting it makes it
active now. By default, dotfiles does both. Graphical units wait for a
desktop session. Disabling a unit also stops it. A timer can be active
while its one-shot service sits idle. That's normal. The
[systemctl reference](https://www.freedesktop.org/software/systemd/man/latest/systemctl.html)
explains unit states, enablement, and masking.

Dotfiles checks the actual unit state even if an earlier package or link
task failed. The first-login service calls the `dot` launcher, so enabling
it waits for launcher installation when both tasks are selected.

This task requires systemctl and doesn't run in CI. In WSL, systemd must be running
or degraded. An offline manager skips the task. A failed status query is
an error, not evidence that systemd is offline.

Without a running user manager, dotfiles creates enablement links for the
next login. During Arch chroot provisioning it also prepares system links
for the next boot without querying, reloading, or starting a manager in
the chroot.

## Configuration

Edit
[conf/systemd-units.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/systemd-units.toml).

This example enables a user backup timer and a system trim timer, then
retires the old user timer. Substitute units that already exist. These
declarations don't create unit files.

```toml title="conf/systemd-units.toml (example)"
[linux]
units = [
  "backup.timer",
  { name = "fstrim.timer", scope = "system" },
  { name = "old-backup.timer", enabled = false },
]
```

A name alone means an enabled user unit. Use a table to change the defaults:

| Field | Meaning |
|---|---|
| `name` | Required. Use the canonical name with its suffix, not an alias. |
| `scope` | `user` by default, or `system` for the whole machine |
| `enabled` | Defaults to true. Set to false to stop and disable the unit. |
| `graphical` | User units only. Defaults to false. Set to true to wait for a graphical session before starting. |

Use one of these suffixes: `.service`, `.timer`, `.socket`, `.target`, `.path`,
`.mount`, `.automount`, or `.swap`. If systemd reports an alias, declare the
underlying unit instead.

While `graphical-session.target` is inactive, dotfiles enables requested
graphical units for the next session but doesn't check or repair their
running state or Thunar preferences. Run the task again in a graphical
session for those checks. With a live user manager, `enabled = false`
still stops and disables a graphical unit outside the session.
If dotfiles can't determine the session state, it stops rather than guessing.

### With a live manager

- Enabled units need persistent enablement. Runtime-only enablement isn't
  enough. If a condition prevented startup, dotfiles retries so systemd
  checks the condition again. This can prompt for sudo authorization even
  if the unit stays stopped.
- A static unit without install instructions can't be enabled. Declaring
  it disabled still stops it even though there are no links to remove.
- If systemd reports an indirect unit, declare the unit that owns the install links;
  disabling an indirect unit can remove links belonging to another unit.
- Disabling is not masking, so another unit may still start it later. If an
  administrator enabled a user unit globally for all users, a per-user disable cannot
  prevent it from starting at next login; coordinate with the administrator first.
  A temporary mask also hides whether a unit will start once the mask expires, so
  dotfiles cannot confirm permanent disablement until the mask expires or is lifted.
- When a locally installed user unit already has enablement links, dotfiles reconciles
  changed `WantedBy` and `RequiredBy` targets using the same directive support as
  offline enablement. Other units use systemctl directly.
- Dotfiles reloads the system manager when it reports a stale definition for a
  configured system unit.

User unit files typically arrive via home symlinks, while packages provide others.
System changes may require sudo. In WSL, [restart the distribution](../guides/windows-and-wsl.md#restart-and-verify-wsl)
after configuring systemd. Editing the file won't start it in the current session.

### First-login and Thunar services

- **First-login service (`dotfiles-first-login.service`):** Once the deferred VS Code
  extensions marker is gone, an enabled unit can stay idle. When the marker exists (as
  a regular file, not a symlink), dotfiles queues the idle service; it waits for the
  current update to release its run locks, installs the deferred extensions, and then
  takes the queue-directory lock on `~/.local/state/dotfiles/` (the same `flock` the
  producer holds while writing the marker) to compare and remove the marker. Newer
  selections remain queued and interrupted runs can retry from the marker. If the queue
  is busy, the service leaves it alone and retries after five minutes; if an update
  reports a busy queue, rerun once the other operation completes.
- **Thunar settings service:** After the managed service has run, dotfiles checks its
  managed preferences and reruns the service if any value differs. Both the check and
  the service run the installed helper, including any overlay replacement.

### Without a live user manager

Without a live user manager, dotfiles prepares per-user enablement links for the next
login instead of starting services. If manager access is denied or its state cannot be
determined, the task stops rather than editing links offline. Offline enablement
follows these rules:

- Masked units cannot be enabled offline, even when a drop-in supplies install targets.
- Disabling a unit removes matching enablement links even if the unit file is gone, and
  enablement links keep working after managed home links are materialized as local
  copies during removal.
- Unit-specific drop-ins for `WantedBy` and `RequiredBy` are honored: when targets
  change, dotfiles adds the requested links and removes obsolete ones.
- Templates, other install relationships, and install directives inside shared drop-ins
  require a live user manager and are reported instead of partially enabled.
- Conflicting declarations for the same scope and unit are rejected.

See [What it does](#what-it-does) for when the task applies. Contributors modifying
offline unit lookup should start with the [offline enablement implementation](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/resources/systemd_unit/offline.rs),
and changes to `[Install]` parsing live in the [target parser](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/resources/systemd_unit/install_targets.rs)
and its [regression tests](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/resources/tests/systemd_unit_install_targets.rs).

### Check enablement and running state

Replace `backup.timer` with a user unit on your machine:

```sh
systemctl --user is-enabled backup.timer
systemctl --user status backup.timer
```

For system-scope units, omit `--user` and pass the system unit name. A disabled or
inactive unit often exits non-zero; compare the output with your declaration rather
than treating every non-zero exit as a broken install, and check service logs when a
unit fails to start instead of just re-enabling it.

## Preview and apply

Inspect commands and drop-ins before enabling a unit. For example, the daily
`~/tmp` cleanup scans directory entries. On filesystems that update directory
access times, the scan itself can prevent empty directories from reaching the
eight-day cleanup threshold. It doesn't refresh access times on regular files
inside them.

Preview the desired enablement and running state for your selected units:

```sh
dot -n -o systemd
```

Verify unit names, user/system scope, and any `enabled = false` entries, and resolve
missing unit files or manager requirements before [applying the
change](task-reference.md#preview-and-apply). Review unit commands first, especially
timers that run cleanup tasks. Afterward, confirm state with the `systemctl` commands
above (and check offline user enablement again after a real login).

## Removal

To stop a managed unit, set `enabled = false` and apply the reviewed change while the
declaration is still active. Deleting the entry alone does not disable or stop the
unit, and `dot rm` never changes service state.
