---
title: Config diagnostics
description: Use dot check to report semantic TOML configuration problems in conf/ and fail on warnings as well as errors.
---

# Config diagnostics

Even valid TOML can ask for two different values for the same setting.
This check reports conflicts and invalid declarations in the main checkout
and overlay, including some outside your selected profile. It doesn't test
package availability or whether this machine can apply every setting.

| Task detail | Value |
|---|---|
| Selector | `diagnostics` |
| Commands | `check` |
| Scope and tools | Active configuration and individual declarations in inactive categories |
| Task dependencies | None; configuration loads before task selection |
| Implementation | [app/validation/checks.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/validation/checks.rs) |

## What it checks

Dotfiles checks the active configuration for platform compatibility and
conflicts, such as two different settings for the same systemd unit. It
also checks individual declarations before category filtering and overlay
replacement. For example, an invalid permission mode in a desktop section
can fail a check run with the base profile.

Both errors and warnings fail this task, even when the same warning
wouldn't stop an update.

Required TOML files must parse before task filtering runs. Selecting only
this check cannot bypass syntax errors (see
[Loading and reload behavior](../guides/configuration-basics.md#loading-and-reload-behavior)).
Each finding prints its severity, source, item, diagnostic code, and message so
you can jump straight to the offending declaration. For missing tracked files
on disk rather than declaration conflicts, run
[Symlink sources](symlink-sources.md).

## Run the check

```sh
dot check -o diagnostics
```

Resolve each reported finding in its source file and rerun. For combined source
and analyzer checks, see
[CLI validation](../development/testing.md#cli-validation).
