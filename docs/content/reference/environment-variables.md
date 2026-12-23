---
title: Environment variables
description: Look up dotfiles environment variables for checkout selection, private overlays, release downloads, log storage, CI and terminal color.
---

# Environment variables

Use an environment variable for a temporary override without changing a
saved Git setting. For example, in a POSIX shell this lists the base
profile's tasks for one invocation:

```sh
DOTFILES_PROFILE=base dot list
```

## Checkout and selections

| Variable | Value and default |
|---|---|
| `DOTFILES_ROOT` | Checkout path. The launcher defaults to its installed checkout. The wrapper sets this to its own directory. |
| `DOTFILES_PROFILE` | `base` or `desktop`. If empty or unset, use the saved profile, then prompt where supported. |
| `DOTFILES_OVERLAY` | Overlay directory, relative to the working directory or absolute. If empty or unset, use the saved overlay, if any. |

`--root`, `--profile` and `--overlay` take precedence inside the CLI.
The launcher uses the root variable **before** the CLI starts, to locate
the wrapper. A directly invoked binary has its own [root search order](configuration-files-and-paths.md#checkout-root).
An empty overlay variable doesn't clear a [saved selection](state-and-storage.md#saved-selections).

## Release downloads

| Variable | Scope and default |
|---|---|
| `DOTFILES_RELEASE_REPO` | Wrapper download publisher as `owner/repo`. Defaults to the GitHub repository identified by `origin`. Doesn't retarget an installed release. |
| `DOTFILES_SKIP_SELF_UPDATE` | Set to `1` to keep the current CLI during updates and removals. By default eligible binaries check for releases. Doesn't disable bootstrap or Git sync. |
| `DOTFILES_SKIP_ATTESTATION` | Set to `1` to skip build provenance verification for both bootstrap and self-update. Checksums remain mandatory. |
| `GH_TOKEN`, `GITHUB_TOKEN` | Release discovery tries these in order before an unattended GitHub CLI login. Automated verification can't rely on an interactive Linux keyring. |

Don't bypass an unexplained [verification failure](wrapper-and-self-update.md#build-provenance-verification).
Keep credentials out of tracked files and shared diagnostics.

## Execution and output

| Variable | Effect when set |
|---|---|
| `CI` | Any value, even empty or `false`, enables [CI behavior](automation-and-concurrency.md#unattended-runs). Unset it to leave CI mode. |
| `DOTFILES_LOG_DIR` | Nonempty path to the entire log directory, including for `dot log`. Relative paths are accepted. |
| `XDG_STATE_HOME`, `HOME` | Linux state directory and home fallback for [log locations](run-logs.md#log-locations) |
| `LOCALAPPDATA`, `USERPROFILE` | Windows local data directory and profile fallback for logs |
| `NO_COLOR` | A nonempty value disables automatic color. Takes priority over `CLICOLOR_FORCE`. |
| `CLICOLOR_FORCE` | A nonempty value other than `0` forces automatic color even in a pipe. |

Explicit [color options](cli-reference.md#color) override those variables.
Changing the log directory doesn't move existing history or change the
[home lock](state-and-storage.md#run-locks).
