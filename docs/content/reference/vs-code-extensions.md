---
title: VS Code extensions
description: Declare Visual Studio Code (VS Code) extension IDs, install missing extensions for the selected profile, and handle unavailable launchers or chroot deferral.
---

# VS Code extensions

Dotfiles installs missing extensions into **one edition** of VS Code,
preferring Insiders over stable. It doesn't pin or upgrade extensions.
Both editions can still share [editor settings](../guides/visual-studio-code.md).

| Task detail | Value |
|---|---|
| Selector | `vscode` |
| Commands | `up` |
| Availability | Configured extensions or a deferred first-login install |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Packages](packages.md) and [AUR packages](aur-packages.md) (conditional); [Systemd units](systemd-units.md) (first-login setup) |
| Implementation | [editors/vscode_extensions.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/editors/vscode_extensions.rs) |

## What it does

CLI discovery prefers `code-insiders` over `code` on Linux, and `code-insiders.cmd`
over `code.cmd` on Windows. On Linux, a dotfiles Insiders shim whose underlying editor
was removed is skipped. All configured extensions install into the chosen CLI even if
stable VS Code is currently open. There is no editor-selection setting.
If neither CLI is available, the task skips.

### Partial installs and retries

Dotfiles lists installed IDs before and after installation. It reports an
extension as applied only if its install command succeeded **and** the ID
appears in the final list. A failed command still counts as a failure even
if the extension appears afterward.

If the final query fails or you cancel the run, some extensions may already
be present. Retry the task to get a fresh list and install only missing IDs.

### First graphical login on Arch

In an Arch chroot, the selected configuration must link
`dotfiles-first-login.service` and enable it as a user unit. A preview
checks those declarations, not the editor or the installed service.
During apply, dotfiles verifies that the unit is installed and enabled for
the graphical session before queuing the extension IDs, profile, and overlay.
Selecting only `vscode` doesn't install or enable the service.

At first graphical login, the [service](systemd-units.md#first-login-and-thunar-services)
uses the queued IDs, even if the declarations have changed since provisioning.
If deferral failed, rerun the task after logging in.

## Configuration

Edit
[conf/vscode-extensions.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/vscode-extensions.toml).

```toml title="conf/vscode-extensions.toml (excerpt)"
[desktop]
extensions = ["rust-lang.rust-analyzer", "tamasfe.even-better-toml"]
```

Use full `<publisher>.<extension>` Marketplace IDs rather than display names shown in
the editor. Duplicate IDs (including case-only differences) install once using the
first spelling.

The [VS Code command-line reference](https://code.visualstudio.com/docs/configure/command-line)
documents listing, installing, and uninstalling extensions.

## Preview and apply

Preview missing extensions with your configured launcher:

```sh
dot -n -o vscode
```

Review the missing IDs and pass `--verbose` to confirm which editor CLI was selected.
If no CLI is available, install the editor and make its launcher discoverable before
retrying. After [applying the reviewed change](task-reference.md#preview-and-apply),
check that edition's Extensions view or run its CLI with `--list-extensions` (or check
after first graphical login when provisioning inside a chroot).

## Removal

Installed extensions stay put when you remove declarations or run `dot rm`.
Use the editor's Extensions view to uninstall or update extensions; this file declares
extensions to ensure are installed, not an uninstall list.
