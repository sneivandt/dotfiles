---
title: Arch desktop
description: Understand the Hyprland session, Quickshell bar, desktop services, appearance, shortcuts, and screen locking.
---

<script setup>
import workspaceScreenshot from "../assets/arch-desktop-workspace.png";
</script>

# Arch desktop

The `desktop` profile builds a Wayland workstation on Arch Linux around
Hyprland (configured in Lua) and a custom Quickshell bar with popups for
workspaces, network, media, volume, markets, calendar, and power controls.
Sessions launch through UWSM on `tty1`, and systemd user services run the
background daemons. The desktop uses Tokyo Night colors for Hyprland,
Quickshell, GTK apps such as Thunar, notifications, the launcher, and the
lock screen. Qt Widgets apps use KvArcDark through Kvantum by default.

Choose `desktop` in [Getting started](getting-started.md) to install it, or
browse the [everyday shortcuts](#everyday-shortcuts),
[customization files](#where-to-customize), and
[session layout](#session-and-services) directly.

<figure>
  <a :href="workspaceScreenshot" aria-label="Open the full-size Hyprland workspace screenshot">
    <img :src="workspaceScreenshot" alt="Three tiled windows beneath the Quickshell bar" width="1920" height="1080">
  </a>
  <figcaption>
    <p>The docs, a Codex CLI demo conversation, and sample update output are
    tiled on workspace 1. The dot beside the active workspace in the bar
    marks workspace 2. Select the screenshot to view it full size.</p>
  </figcaption>
</figure>

## Start the desktop

Save your work and log in as your normal user through Zsh on `tty1`. The
managed login profile asks UWSM (Universal Wayland Session Manager) whether
it can start Hyprland. Opening a terminal inside the desktop does not launch
a second session.

If you stay at a prompt, check that this is an interactive login on `tty1`,
`~/.zprofile` and `~/.config/shell/profile-arch-desktop.sh` are readable,
and `uwsm` is installed. If a previous session is still stopping, the profile
waits up to 15 seconds, then checks again. If Hyprland starts but the bar
doesn't, [inspect the Quickshell service](#diagnose-a-desktop-problem) rather
than adding another autostart command.

## Everyday shortcuts

`Super` is the Windows/logo key. See
[binds.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/conf/binds.lua)
for the complete mapping.

### Applications and windows

| Shortcut | Action |
|---|---|
| Super + Return | Open Alacritty |
| Super + E | Open your home folder in Thunar |
| Super + P | Open the application launcher |
| Super + O / V | Choose a browser / editor |
| Super + G / C | Open GitHub Copilot / ChatGPT |
| Super + Q | Close the focused window |
| Super + J / K | Focus the next / previous window in the layout |
| Super + Shift + J / K | Swap the window with the next / previous layout position |
| Super + H / L | Narrow / widen the focused window |
| Super + T | Toggle floating mode |
| Super + F | Toggle fullscreen without triggering in-app fullscreen |
| Super + Shift + F | Toggle in-app fullscreen without expanding the window |
| Super + 1–9 | Change workspace |
| Super + Shift + 1–9 | Move the window to a workspace without following it |
| Super + Tab / Shift + Super + Tab | Cycle through occupied workspaces forward / backward |
| Super + End | Lock the session |

ChatGPT uses native Wayland through `~/.config/chatgpt-flags.conf`. The packaged
launcher reads this file whether you open ChatGPT from the app menu, with
Super + C, or by running `chatgpt`. Fully quit the app before testing changes.

### Screenshots

| Shortcut | Capture |
|---|---|
| Super + Shift + S | Select an area for a screenshot |
| Print | Capture the focused monitor |
| Super + Print | Capture the entire desktop |

Press Escape to cancel an area selection. If `slurp` is missing or the focused
monitor cannot be identified, the corresponding shortcut saves and copies
nothing.

Each capture saves a PNG in `~/screenshots` and copies it to the clipboard.
The file stays there even if copying fails. The daily
[cleanup timer](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-screenshots.service)
deletes only regular files directly in `~/screenshots` whose names match
`YYYYMMDD-HHMMSS-PID.png` and whose last modification was at least 31 full
days ago. To keep a capture, rename it outside that pattern or move it into
a subdirectory. The timer leaves symlinks and directories alone.

### File manager and default apps

Thunar is the default file manager, styled with the shared Tokyo Night GTK
colors. At login, the session configures Thunar for Compact View, hidden files
shown, and the shortcuts side pane hidden. Press **Ctrl + H** to toggle hidden
files and **Ctrl + B** to toggle the shortcuts pane while browsing. GVFS
handles trash and removable drives.

Opening files from Thunar launches `imv` for PNG, JPEG, and WebP images, `mpv`
for MP4, WebM, and Matroska videos, File Roller for ZIP and common tar
archives, and Chromium for PDFs. Edit
[the default file handlers](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hyprland-mimeapps.list)
if you want different defaults; keeping them in `~/.config/hyprland-mimeapps.list`
gives them precedence in Hyprland sessions without conflicting with apps that
rewrite `~/.config/mimeapps.list`.

### Media keys

Media bindings use standard `XF86` symbols rather than physical F-key
positions, so your keyboard's Fn mode controls which keys send them. Fallback
shortcuts are always available:

| Shortcut | Action |
|---|---|
| Super + F1 | Toggle output mute |
| Super + F2 / F3 | Lower / raise output volume by 5% |
| Super + F4 | Toggle microphone mute |
| Super + F5 / F6 | Lower / raise display brightness by 5% |

Volume follows the default output via `wpctl` and can go above 100%. Playback
keys control the same player as the bar. They fall back to `playerctl` when
Quickshell IPC is unavailable. Dedicated hardware media keys also work on the
lock screen. The `Super + F*` fallbacks do not. Volume and brightness changes
appear in Quickshell's bottom-center OSD when the shell is running, falling back
to Mako progress notifications otherwise.

[brightness.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/scripts/brightness.sh)
adjusts display backlights (never keyboard LEDs), keeps brightness above zero,
and exits cleanly if no backlight is exposed. External monitors usually require
separate DDC/CI setup unless their driver exposes a standard backlight device.

## Bar and menus

Click a workspace on the left to switch to it. The controls on the right
include network, media, volume, [Markets](#markets), battery status when
available, and the clock. Click the clock to open the calendar.

![Quickshell calendar open below the bar clock, showing the current month and highlighting the selected day.](../assets/arch-desktop-calendar.png)

- **Network:** Open the menu to choose a saved network, enter a Wi-Fi
  password, or disconnect from Wi-Fi. Right-click for the connection editor,
  including enterprise Wi-Fi.
- **Volume:** Scroll the icon to adjust the default output or middle-click to
  mute. **REC** appears next to the icon while an app has an active PipeWire
  capture connection to an input, including a non-default one; microphone mute
  and capture status also appear in the tooltip and on the **Microphone** tab.
  Open the menu and switch between **Output** and **Microphone** to select the
  default device, toggle mute, or adjust output volume or microphone gain up to
  150%.
- **Media:** Click to play or pause, middle-click for the previous track, or
  right-click for the next. A playing player takes precedence over a paused
  one; Spotify wins ties.
- **Power:** Lock immediately, or confirm logout, restart, or shutdown.

Only one popup opens at a time, even across monitors. The bar reserves space
for tiled windows and sits behind floating and fullscreen windows.

Network status follows live events from `nmcli monitor`, falling back to
ten-second polling if the monitor or NetworkManager is temporarily unavailable.
Opening the network menu scans nearby Wi-Fi networks and lists saved profiles
(disambiguating multiple profiles on one adapter by profile name, pinned AP
address, or UUID; hover or tab to read truncated labels).

### Tray applications

GitHub Copilot, ChatGPT, and Spotify display monochrome brand icons in the
regular tray whenever those apps expose tray items; all other apps keep their
own icons. Context menus, middle-click, and scrolling work normally.

Left-click any tray icon to activate its app or open its menu. Copilot uses a
dedicated launcher script whose failures appear in both its tooltip and log.

### Markets

The Markets menu fetches quotes when opened and refreshes every five minutes
while it remains open, plus on demand via its refresh button. If a refresh
fails, the menu names the symbols showing cached prices and lists any without
a quote separately. Each cached price keeps its original timestamp and gets a
stale label after 15 minutes. Defaults live in
[stocks.py](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/quickshell/helpers/stocks.py);
override the tracked list locally in `~/.config/quickshell-stocks.json` (or the
file named by `DOTFILES_STOCKS_CONFIG`) using a JSON array (or `{"quotes": [...]}`)
of objects with `query` and optional `symbol`, `name`, and `prefix` fields.
If the file is unreadable or invalid, the menu warns that it is using the
default watchlist. Fix the file and refresh to switch back.
The menu uses `name` when the provider omits the instrument name. Changes to
the fallback name or price prefix take effect on the next refresh, even
when prices come from the cache. The prefix only changes the label.

## Screen locking and suspend

[hypridle.conf](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/hypridle.conf)
locks the screen after **10 minutes** of inactivity and turns displays off
after **15 minutes** (idle inhibitors can postpone both). Turning off displays
leaves the machine awake rather than suspending it.

Before suspend, Hypridle requests a lock and waits for Hyprland to confirm it.
Because systemd enforces a finite sleep-inhibit timeout, **if locking fails,
the machine may still suspend**. Waking turns the displays back on; it does
not unlock a successfully locked session. If locking is unreliable, use
Super + End and confirm the lock screen appears before suspending.

Hyprlock uses a solid Tokyo Night background with animations disabled in
[hyprlock.conf](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/hyprlock.conf).

## Where to customize

Edit the tracked files under
[symlinks/config/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/)
rather than installed copies. The link exposes new contents immediately, but
when they take effect [depends on the component](#reloading-changes).

For machine-specific changes, [override the linked target](private-overlays.md#replace-an-application-file).
Check [conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml)
first: `config/hypr/conf` and `config/quickshell` are directory links.
Replace the whole directory in an overlay, not a single file beneath it.

| Change | Start here |
|---|---|
| Monitor arrangement | [monitors.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/conf/monitors.lua) |
| Keyboard, mouse, and touchpad | [input.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/conf/input.lua) |
| Window and application shortcuts | [binds.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/conf/binds.lua) |
| Window appearance | [appearance.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/conf/appearance.lua) |
| Bar colors, typography, spacing, and motion | [Theme.js](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/quickshell/lib/Theme.js) |
| Bar contents and layout | [Bar.qml](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/quickshell/bar/Bar.qml) |
| Popup placement, focus, dismissal, and scrolling | [ShellPopup.qml](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/quickshell/components/ShellPopup.qml) |
| Notification spacing | [mako/config](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/mako/config) |
| Qt 5 and Qt 6 widget theme | [Kvantum settings](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/Kvantum/kvantum.kvconfig) |

Qt Widgets applications use Kvantum's KvArcDark theme unless you already set a
different `QT_STYLE_OVERRIDE`. After updating an existing machine, log out and
back in so UWSM exports the style to newly launched apps. Quickshell manages
its own styling independently.

[hyprland.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/hyprland.lua)
loads the Lua modules in `hypr/conf/`. Stick to that Lua format rather than
pasting plain `hyprland.conf` snippets.

Chromium policies are managed separately as administrator-owned JSON fragments
under
[system/chromium/policies/](https://github.com/sneivandt/dotfiles/tree/main/system/chromium/policies/),
with mandatory policies in `managed/dotfiles.json` and overridable defaults in
`recommended/dotfiles.json`. The
[System files](../reference/system-files.md) task
merges them into `/etc/chromium/policies/`; changes apply on the next Chromium
restart or when you select **Reload policies** on `chrome://policy`.

## Reloading changes

Quickshell watches its linked sources and reloads automatically when you save,
keeping the last valid shell running if a reload hits an error.

For manual reloads, use `hyprctl reload config-only` (and `hyprctl
configerrors` to check for issues) for Hyprland, and `makoctl reload` for
notifications. Fuzzel reads its config each time it launches, while already
open GTK applications may need a restart to pick up theme changes.

## Session and services

The managed [zprofile](https://github.com/sneivandt/dotfiles/blob/main/symlinks/zprofile)
starts `hyprland-uwsm.desktop`. Before a graphical session starts, dotfiles
enables the selected graphical services meant to run, without starting them.
UWSM activates
`graphical-session.target` when the session launches and exports shared
Wayland and toolkit environment variables from
[uwsm/env-hyprland.d/session.sh](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/uwsm/env-hyprland.d/session.sh),
backed by matching fallbacks in
[conf/env.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/conf/env.lua)
for direct Hyprland launches.

```mermaid
flowchart TB
    accTitle: Who starts the Arch desktop components
    accDescr: The managed Zsh profile starts UWSM from tty1. UWSM starts Hyprland and manages graphical-session user services; these services run Quickshell, idle management, wallpaper, and notifications instead of using Hyprland autostart.
    Login["Zsh login on tty1"] --> UWSM["UWSM starts Hyprland"]
    UWSM --> Target["Graphical session target"]
    Target --> Services["Bar and session services"]
```

Long-running desktop daemons run as systemd user services rather than Hyprland
`exec-once` lines: Quickshell, Hypridle, Hyprpaper, Mako, Gammastep, the
keyring, and the polkit authentication agent. On the system side, dotfiles
enables NetworkManager, disables the standalone network tray applet, and
deliberately leaves `dhcpcd.service` untouched so a failed NetworkManager
startup cannot cut off network access (if your machine uses `dhcpcd`, confirm
`nmcli device status` is connected before disabling `dhcpcd.service` manually).
Audio is handled by PipeWire and WirePlumber.

Unit declarations live in
[conf/systemd-units.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/systemd-units.toml),
and custom user units live under
[config/systemd/user/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/systemd/user/).
See the [Systemd units task](../reference/systemd-units.md) for how units are
selected and how to disable one before removing its entry. Preserve the
graphical-session lifetime and safety directives when editing custom units.

For XDG desktop portals, Hyprland handles screen sharing and GTK handles file
choosers, configured in
[hyprland-portals.conf](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/xdg-desktop-portal/hyprland-portals.conf).

## Diagnose a desktop problem

Inspect the affected component before restarting the whole session:

```sh
hyprctl configerrors
systemctl --user status quickshell.service
journalctl --user -u quickshell.service -b
```

Swap `quickshell.service` for whichever unit is misbehaving, and review
journal logs for private paths or details before sharing them.

See [Service changes are not visible](troubleshooting.md#service-changes-are-not-visible)
for inactive units and keyring issues, or read
[Windows and WSL](windows-and-wsl.md) if you also run dotfiles on Windows.
To exercise desktop helpers and UI logic in isolation without restarting a
session, see the [desktop shell tests](../development/testing.md#desktop-shell).
