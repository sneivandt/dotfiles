---
title: Developer Mode
description: Enable Windows Developer Mode machine policy for file symlinks and understand Administrator requirements, junctions, and persistent settings.
---

# Developer Mode

[Developer Mode](https://learn.microsoft.com/en-us/windows/advanced-settings/developer-mode)
lets your Windows account create file symlinks without running all of setup
as Administrator. Enabling it affects the whole machine, not just your account.

| Task detail | Value |
|---|---|
| Selector | `developer-mode` |
| Commands | `update` |
| Availability | Windows |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | None |
| Implementation | [system/developer_mode.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/system/developer_mode.rs) |

## What it does

Enables the machine-level Developer Mode policy when unset, which requires
Administrator rights. [Symlinks](symlinks.md) waits for this task and then
checks its own link capability, so unavailable Developer Mode never blocks links that
are already correct or directory junctions that work without it.

Home symlinks stay in your original user process and recheck file-link capability once
this task finishes. If file links remain unavailable, they are skipped instead
of being delegated to a potentially different Administrator account. See
[Windows elevation](../guides/windows-and-wsl.md#elevation) and
[Developer Mode and symlinks](../guides/windows-and-wsl.md#developer-mode-and-symlinks).

There are no TOML settings for this task. It sets
`AllowDevelopmentWithoutDevLicense` under
`HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock` to DWORD `1`.
Check your organization's device policies before applying it. The
[Registry task](registry.md) only changes current-user settings and can't
enable Developer Mode.

## Preview and apply

Preview whether the machine's Developer Mode policy needs enabling:

```sh
dotfiles update --only developer-mode --dry-run
```

Confirm that the proposed change is the machine-wide value described above. If
organizational policy or elevation blocks it, resolve that restriction before
applying. Afterward, preview
[Symlinks](symlinks.md) to see what link work remains.

## Removal

Developer Mode stays enabled after removal. To turn it off, use Windows
Settings after checking whether any applications or file symlinks depend on it.
