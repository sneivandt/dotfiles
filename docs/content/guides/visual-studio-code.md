---
title: Visual Studio Code
description: Find shared VS Code settings and keybindings, choose where extensions install, and troubleshoot missing extensions on local and remote hosts.
---

# Visual Studio Code

The desktop profile installs VS Code Insiders on Arch and Windows and links
shared settings into both stable and Insiders user directories. Changing a
preference in one edition can affect the other. Extensions, by contrast,
[install into one edition](#extensions).

- [settings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/settings.json)
  sets the Tokyo Night theme, Source Code Pro font, word wrap, save on focus
  change, and default terminal (Zsh on Linux, PowerShell on Windows).
- [keybindings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/keybindings.json)
  removes several default Ctrl+R bindings, including Open Recent.

To borrow just the colors, install `enkia.tokyo-night` in the edition
you use and select **Tokyo Night** as the color theme. Copying
`workbench.colorTheme` alone doesn't install the extension.

Editor and extension updates are manual. Changes in the settings UI can
write through the link, so review `git diff` afterward.

These paths are relative to your home directory. The base profile omits them:

- Linux: `.config/Code/User/` and `.config/Code - Insiders/User/`
- Windows: `AppData/Roaming/Code/User/` and `AppData/Roaming/Code - Insiders/User/`
- Linux remote servers: `.vscode-server/data/Machine/settings.json` and
  `.vscode-server-insiders/data/Machine/settings.json`

Remote server paths receive `settings.json` only. Run dotfiles inside each host
home that owns those directories: configuring Windows does not configure WSL or
a remote Linux box, and workspace settings can still override user settings.

## Try a preference in one project

The shared settings turn word wrap on. To try working without it, open
a local folder, run **Preferences: Open Workspace Settings (JSON)** from
the Command Palette, and set `"editor.wordWrap": "off"` in the existing
object. Long lines should now scroll horizontally without changing the
shared user settings. Remove the override to inherit the user setting again.

For a single folder, VS Code saves this change in `.vscode/settings.json`.
Check whether the project tracks that file before committing a personal
preference.

## Find out what Ctrl+R runs

Run **Developer: Toggle Keyboard Shortcuts Troubleshooting** from the Command
Palette. Return focus to the editor, press Ctrl+R, then repeat with the
integrated terminal focused. Compare the matching commands in the Output
panel. Run the same troubleshooting command again to stop logging.

In [keybindings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Code/User/keybindings.json),
the minus sign in `-workbench.action.openRecent` removes a default binding.
It doesn't assign Ctrl+R to another command. To remove only Open Recent,
add only that object to your existing keybindings array. The other entries
also remove shortcuts such as Ctrl+R Ctrl+R for Rename.

To restore Open Recent, remove just its object from the shared array and
save. Test again in the editor.
If another command wins, open **Preferences: Open Keyboard Shortcuts** and
search for `@keybinding:ctrl+r` to compare the **When** and **Source** columns.

## Extensions

Add Marketplace IDs to [conf/vscode-extensions.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/vscode-extensions.toml).
The [VS Code extensions task](../reference/vs-code-extensions.md) prefers
Insiders when both command-line tools are available. If an extension seems
to be missing, check the selected edition before reinstalling:

```sh
dot -n -o vscode -v
```

The list installs missing extensions without pinning versions or uninstalling
removed IDs; use VS Code's Extensions view for upgrades and removals, or add
personal IDs in a private overlay.

On Arch, the managed Insiders launcher and URL handler store credentials in
GNOME libsecret (see
[GNOME Keyring stays locked](troubleshooting.md#gnome-keyring-stays-locked) if
sign-in fails). During chroot provisioning, extension installation is deferred
to the first graphical login when the first-login user service is enabled.

If installation fails, set `run_id` to the [failed run ID](troubleshooting.md#read-the-failed-run)
and run `dot log --id "$run_id" --task vscode -v`.
