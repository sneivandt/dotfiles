---
title: Alacritty and tmux
description: Change terminal fonts and colors, split windows, switch sessions, and move between tmux panes and Vim splits.
---

# Alacritty and tmux

Edit [alacritty.toml](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/alacritty/alacritty.toml)
for the Arch desktop terminal's font, colors, and scrollback. Edit
[tmux.conf](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/tmux/tmux.conf)
for sessions, panes, and shortcuts on either Linux profile. You can use
the tmux bindings in other terminals too.

## Change Alacritty fonts and colors

In `alacritty.toml`, change `size` under `[font]` to resize the text. To replace
Source Code Pro, change `family` under both `[font.normal]` and `[font.bold]`.

To try a lighter background, change `background` under `[colors.primary]`
from `"#1a1b26"` to `"#283457"`. Save the file and open a new Alacritty
window. The area behind the shell prompt should be lighter, with the same
text color. Restore the original value to undo the change. If the file is
linked, saving it also changes your checkout.

Shift+Home and Shift+End jump to the top and bottom of Alacritty's scrollback.

## Leave a session running and return to it

From a shell outside tmux, start a session named `work` or attach to it
if it already exists:

```sh
tmux new-session -A -s work
```

Press Ctrl+B, release it, then press `d` to detach. You're back in the
outer shell, but the panes and their programs keep running. Use `tmux ls`
to check that `work` is still listed. Repeat the command above to return.
If you want to check for a lost session without creating a new one, use
`tmux attach -t work` instead.

## Work with panes and windows

Press Ctrl+B, release it, then press one of these keys. The session name
turns yellow while tmux waits for the second key.

| Key | Action |
|---|---|
| `n` | Open a window in the current directory |
| Ctrl+B | Go to the next window |
| `s` / `v` | Split into rows / columns in the current directory |
| `r` | Resize the current pane to 12 rows |
| `f` | Switch sessions or windows with fzf, or the built-in tree if fzf is missing |
| `z` | Toggle pane zoom. A zoomed window shows `[Z]`. |

To move between panes, use Ctrl+H/J/K/L without the prefix. In Vim or
Neovim, tmux passes those keys to the editor. Add Alt to the same
combinations to resize the tmux pane left, down, up, or right.

If Ctrl+Backspace moves left instead of deleting the previous word at the
shell prompt, your terminal may be sending Ctrl+H. Alacritty's Backspace
binding sends Escape followed by the DEL character instead. Borrow that binding
alongside the tmux shortcuts if you want both keys to work independently.

## Check a tmux shortcut after editing it

Opening another window doesn't reload the running server's bindings.
After reviewing your changes, run these inside a pane to reload the
managed configuration and inspect the split shortcut:

```sh
tmux source-file ~/.config/tmux/tmux.conf
tmux list-keys -T prefix v
```

Look for `split-window -h` and `pane_current_path`. Press Ctrl+B, then
`v`. The new pane should open beside the old one in the same directory.
Reloading affects other sessions on that server too. Removing a binding
from the file doesn't undo a binding the server already loaded.

## Copy output from one pane

Alacritty scrolls the terminal as a whole. To look back through just one
pane, focus it and press Ctrl+B, then `[`. Move with the arrow keys, press
`v` to start a selection, extend it, then press `y` to copy and leave copy
mode. This binding calls the shared
[clipboard helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/clipboard.sh),
so put it at `~/.config/shell/clipboard.sh` or adjust `copy_cmd` in your
tmux configuration. The selection keys use tmux's vi copy mode.
