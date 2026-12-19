---
title: Alacritty and tmux
description: Change terminal fonts and colors, split windows, switch sessions, and move between tmux panes and Vim splits.
---

# Alacritty and tmux

On the Arch desktop, [Alacritty](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/alacritty/alacritty.toml)
controls the font, colors, and scrollback. Change `size` under `[font]` to
resize the text. Shift+Home and Shift+End jump to the top and bottom of the
scrollback. Ctrl+Backspace deletes a word at the shell prompt instead of
moving to the pane on the left in tmux.

## Work with panes and windows

Both Linux profiles share the [tmux configuration](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/tmux/tmux.conf).
Press Ctrl+B, release it, then press one of these keys. The session name
turns yellow while tmux waits for the second key.

| Key | Action |
|---|---|
| `n` | Open a window in the current directory |
| `s` / `v` | Split into rows / columns in the current directory |
| `r` | Resize the current pane to 12 rows |
| `f` | Switch sessions or windows with fzf, or the built-in tree if fzf is missing |
| `z` | Toggle pane zoom. A zoomed window shows `[Z]`. |

To move between panes, use Ctrl+H/J/K/L without the prefix. In Vim or
Neovim, tmux passes those keys to the editor. Add Alt to the same
combinations to resize the tmux pane left, down, up, or right.

## Copy output from one pane

Alacritty scrolls the terminal as a whole. To look back through just one
pane, focus it and press Ctrl+B, then `[`. Move with the arrow keys, press
`v` to start a selection, extend it, then press `y` to copy and leave copy
mode. This binding calls the shared
[clipboard helper](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/shell/clipboard.sh),
so copy that helper too if you borrow the binding.
