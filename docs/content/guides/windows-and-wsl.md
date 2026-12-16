---
title: Windows and WSL
description: Prepare Windows, handle elevation and symlink requirements, and manage Windows and Windows Subsystem for Linux (WSL) configuration.
---

# Windows and WSL

Run setup in **unelevated PowerShell in your normal Windows account**.
If you also use Windows Subsystem for Linux (WSL), keep a separate Linux
checkout inside each distribution you want to configure.

| What do you want to change? | Where to run dotfiles |
|---|---|
| [PowerShell](#powershell-configuration), [WinGet](#packages), [registry preferences](#registry-settings), or [Developer Mode](#developer-mode-and-symlinks) | Windows |
| [Windows Terminal](#windows-terminal) or the [Git editor](#git-editor) | Windows, desktop profile |
| [Memory and networking for all WSL 2 distributions](#windows-host-networking-and-memory) | Windows, using `.wslconfig` |
| [Systemd or Windows PATH imports](#linux-distribution-systemd-and-path) | Inside that distribution, using `/etc/wsl.conf` |
| Bash, Zsh, or [Linux editor settings](application-settings.md) | Inside that distribution |

## Requirements

For the published x86-64 Windows release, use Windows PowerShell or PowerShell 7,
Git for the checkout, and GitHub CLI to verify release provenance. Have
WinGet available if you want the Windows packages. Rust/Cargo and native build
prerequisites are only needed for a [source build](../development/contributing.md).

## Bootstrap

Clone to a permanent path: home links and the launcher will refer back to it.
Review `conf/` and [back up existing home configuration](getting-started.md#back-up-and-restore-a-file)
before moving any conflicting files, directories, or links. For a fork, see
[Using a fork](getting-started.md#using-a-fork). The examples use the release
binary; pass `--build` right after `.\dotfiles.ps1` to compile locally instead.

Open PowerShell in the checkout. If you use a private overlay,
[review its scripts](security-and-trust.md#private-overlays) before
previewing: they can run even in a dry run.

```powershell
.\dotfiles.ps1 update --no-repo-update --dry-run
```

This preview skips Git sync. The wrapper still downloads and verifies a
missing CLI, and the CLI can write a log and save your answer to the profile
prompt. Review how Windows handles links and elevation below, then follow the
[preview](getting-started.md#3-preview-the-selected-work) and
[apply](getting-started.md#4-apply-what-you-reviewed) steps. The examples
use the wrapper so they work before the launcher is installed.

### Download and update failures

Never disable checksum or provenance verification to push past a failed
download; start with [Wrapper download fails](troubleshooting.md#wrapper-download-fails).

Windows locks executables while they are running, which can prevent replacing
an in-use binary during self-update. If self-update fails, read the error
carefully before retrying or moving files. See the
[CLI self-update reference](../reference/cli-reference.md#cli-self-update) for
verification, post-update version checks, and recovery.

## Developer Mode and symlinks

Enabling Windows Developer Mode lets your normal user account create file
symlinks without Administrator privileges. Dotfiles can turn it on for you via
a short-lived elevated task. Directory links can fall back to junctions when
Developer Mode is off, and already-correct links need no elevation at all.

Include the Developer Mode task when previewing link setup. If you didn't
save a profile during bootstrap, specify one on both commands, for example
`--profile base`. Listing tasks won't prompt you.

```powershell
.\dotfiles.ps1 list --graph update --only symlinks --with-deps
.\dotfiles.ps1 update --only symlinks --with-deps --dry-run
```

Omit `--with-deps` to check links without asking dotfiles to enable
Developer Mode. The Symlinks task still checks what your account can do.

If a link fails, use the reported path to choose a fix:

- **File-link permission:** enable Developer Mode, then retry from your normal
  user's terminal. Home links are never delegated to another account.
- **Occupied home destination:** back up the existing entry and move it aside.
  Elevation won't resolve the conflict.
- **Plain-text symlink in the checkout:** repair the source, not the home
  destination.

To check for plain-text symlink placeholders without changing anything:

```powershell
git config --show-origin --get core.symlinks
git ls-files --stage -- symlinks | Select-String '^120000 '
```

Git mode `120000` marks a symlink. Compare each reported source's actual
filesystem type against that mode (an unset `core.symlinks` alone doesn't prove
a checkout is broken). Turning on Developer Mode later won't automatically
convert existing text placeholders into real links: preserve any local edits,
enable Git symlink support, and either restore just the affected sources or use
a fresh symlink-capable clone. Dotfiles rejects detected placeholders rather
than linking plain-text stubs as live configuration.

## Elevation

When Developer Mode is off, dotfiles can ask for UAC consent to enable it
in a short-lived Administrator console. The parent run links
to the child's log. No other dotfiles task goes to that child; UAC might have
authenticated a different account. An already-enabled setting needs no prompt,
and a preview never requests elevation to apply it.

The original process checks whether your account can create file links. If it
still can't create file links, pending file links are skipped; directory links
and already-correct links can proceed.

- Declined UAC prompts or unavailable prompting leave affected tasks skipped.
  Blocking dependents stop, while independent tasks continue.
- Under `--fail-on-skip` or in CI, those skips cause the command to fail.
- A child process that fails or cannot start is reported as a failure, not
  declined consent.

**WinGet installers are separate:** individual installers can still raise their
own UAC prompts even though dotfiles runs the package task unelevated.

If you prefer to enable Developer Mode yourself from an Administrator terminal,
scope the command to that single task:

```powershell
.\dotfiles.ps1 update --only developer-mode
```

Then switch back to your normal terminal for everything else, since running a
full update under a different Administrator account would target that
account's home directory and registry hive.

## Packages

From your normal terminal, preview the active WinGet package IDs:

```powershell
.\dotfiles.ps1 update --only packages --dry-run
```

WinGet tries user scope first. See [Package management](package-management.md#windows)
for installer scope fallback, upgrades, and failure handling. If an installer
requires Administrator rights and you approve a package-only elevated retry,
`--only packages` covers **all active Windows packages**, not just the failed ID.

## Registry settings

Review [conf/registry.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/registry.toml)
even on the base profile. Its tables group
settings by purpose, not by profile. The [Registry task](../reference/registry.md)
changes only the listed values for the current user.

```powershell
.\dotfiles.ps1 update --only registry --dry-run
```

Before applying, record or export the current values you may want back.
Dotfiles doesn't back them up or restore them on removal. Changes cover
console behavior, regional formatting, Explorer, search, and window defaults.
Some take effect only after an application restart or a new login.

## PATH and wrapper

Dotfiles installs the launcher at `%USERPROFILE%\.local\bin\dotfiles.cmd`
and adds its directory to your user PATH. The launcher runs the checkout's
PowerShell wrapper, preferring PowerShell 7 over Windows PowerShell.

Open a new terminal to verify it:

```powershell
Get-Command dotfiles -All
Test-Path "$env:USERPROFILE\.local\bin\dotfiles.cmd"
```

If PATH hasn't refreshed yet, keep calling `.\dotfiles.ps1` directly. If you
have multiple checkouts, remember that `--root` selects configuration rather
than the binary, so invoke the desired checkout's wrapper when both matter.

## PowerShell configuration

The Windows symlink declarations map your PowerShell profile to these
home-relative paths:

| Shell | Managed destination |
|---|---|
| PowerShell 7 | `Documents/PowerShell/Microsoft.PowerShell_profile.ps1` |
| Windows PowerShell | `Documents/WindowsPowerShell/Microsoft.PowerShell_profile.ps1` |

Because these are fixed home-relative paths rather than dynamic Windows Known
Folder lookups, check what each shell actually uses on your machine:

```powershell
$PROFILE.CurrentUserCurrentHost
Test-Path -LiteralPath $PROFILE.CurrentUserCurrentHost
```

OneDrive-redirected Documents folders or embedded hosts like VS Code can look
in a different path. If yours differs, update the home-relative destination in
your [symlink declarations](../reference/symlinks.md#configuration) before
applying (absolute target paths aren't supported, and parent links pointing
outside your home require explicit external-target permission). Always keep one
shared tracked profile instead of maintaining a second copy.

Edit the tracked
[Microsoft.PowerShell_profile.ps1](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/powershell/Microsoft.PowerShell_profile.ps1),
not the installed copy. It configures a path- and Git-aware prompt (highlighting
failed commands, detached refs, and commands lasting 5 seconds or longer),
command history, and predictive suggestions when PSReadLine supports them. If any
startup fragment errors, the profile warns and keeps loading the rest so you
can fix the named fragment and reload. `dot` forwards its arguments to
`dotfiles`. The profile sets `code` for VS Code Insiders and `ai` for Codex
when those commands are available; it preserves read-only and constant aliases.

Open a new PowerShell window to pick up edits. Tab completion for dotfiles
itself is installed separately by the
[Completions task](../reference/completions.md).

## Git editor

The desktop profile links [windows-desktop](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/windows-desktop)
so Git opens VS Code Insiders and waits for you to close the file. Base
doesn't select an editor, but switching back to base leaves an existing
link in place. If Git still opens Insiders, check the source in the
affected repository:

```powershell
git config --show-origin --get core.editor
```

If the source is `~/.config/git/windows-desktop`, inspect and move aside
that link if you no longer want it. A repository-local setting or an
individual [global Git key](../reference/git-config.md) needs a separate edit.

## Windows Terminal

On Windows, the desktop profile links
[settings.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/AppData/Local/Packages/Microsoft.WindowsTerminal_8wekyb3d8bbwe/LocalState/settings.json)
into Windows Terminal's LocalState directory. It uses the Tokyo
Night palette, 100,000-line scrollback history, and Shift+Home / Shift+End
scroll bindings matching Alacritty. It defaults to PowerShell 7 and
includes an Arch WSL profile; if either isn't installed on your machine, edit
the tracked JSON before applying. Changes made in Windows Terminal's settings UI
may write back through the symlink, so check `git diff` afterward.

## WSL

### Windows host: networking and memory

In the Windows checkout, use PowerShell to
[preview the symlinks task](#developer-mode-and-symlinks).
It links [.wslconfig](https://github.com/sneivandt/dotfiles/blob/main/symlinks/wslconfig)
into your Windows home for **all WSL 2 distributions**. It selects NAT
networking, gradual memory reclamation, and sparse VHDs. It doesn't merge an
existing file. Preserve any settings you need before moving it aside.

### Linux distribution: systemd and PATH

From the checkout inside the distribution you want to change:

```sh
./dotfiles.sh update --only system-files --dry-run
```

Review **all** selected system files before applying without `--dry-run`.
The task may prompt for sudo authorization to merge the
[wsl.conf fragment](https://github.com/sneivandt/dotfiles/blob/main/system/wsl.conf)
into `/etc/wsl.conf`. It preserves unrelated INI keys, enables systemd, and
disables automatic Windows PATH imports. Call Windows executables by full
path or add only the directories you want.

### Restart and verify WSL

**Save work in every running distribution before restarting WSL.** From Windows
PowerShell, shut down all distributions so both host and Linux settings take
effect:

```powershell
wsl --shutdown
```

Reopen the distribution and run `systemctl is-system-running` inside it.
Dotfiles can manage services when systemd is running or degraded. If it's
still starting, wait and check again. If it's offline, check the boot
section of that distribution's `/etc/wsl.conf`.

If you use the `ssh-wsl` Zsh helper to link Windows SSH directories, it can
find `cmd.exe` under `C:\Windows` even without Windows PATH imports. For a
different installation, set `WSL_CMD_EXE` to the Linux path of `cmd.exe` or
`WINHOME` to the absolute Linux path of your Windows user profile.

### Copy and paste with Windows apps

In Bash or Zsh, pipe text to `pbcopy` (or `clip`) and use `pbpaste` to read
it back. Tmux copy mode uses the same clipboard helper. It tries Wayland
first, then X11 when the corresponding display and tool are available. In
WSL it can fall back to Windows PowerShell through WSL interop, including
when Windows PATH imports are disabled.

```sh
printf 'First line\nSecond line\n' | pbcopy
pbpaste
```

## Remove

Preview removal using the original profile and overlay while the checkout's
source files are still intact. Review [overlay scripts](security-and-trust.md#private-overlays)
first, just as for an update.

```powershell
.\dotfiles.ps1 remove --dry-run
```

If your saved choices have changed, specify the original profile and overlay
on the command line. **Removal isn't a rollback:** a matching home link
becomes a copy of its current source, not the file that preceded it. Installed
Windows packages, Developer Mode, registry values, and PATH entries stay in
place. Review
[Remove integrations](commands-and-usage.md#remove-integrations) before
applying. Removing Windows links doesn't detach links inside WSL. Handle
each distribution from its own Linux checkout.
