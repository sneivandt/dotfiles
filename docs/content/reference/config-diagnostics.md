---
title: Config diagnostics
description: Report semantic conf/ TOML configuration diagnostics during dotfiles check, failing on both error- and warning-severity findings.
---

# Config diagnostics

Even valid TOML can ask for two different values for the same setting.
This check reports conflicts and unsupported declarations in your profile
and overlay. It doesn't test package availability or whether this machine
can apply every setting.

| Task detail | Value |
|---|---|
| Selector | `diagnostics` |
| Commands | `check` |
| Scope and tools | Loaded configuration |
| Task dependencies | None; configuration loads before task selection |
| Implementation | [app/validation/checks.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/validation/checks.rs) |

## What it checks

Aggregates semantic diagnostics across the combined main and overlay
configuration for the selected profile, including invalid declarations and
entry conflicts. Both error- and warning-severity findings fail this task, even
when the same warning wouldn't stop an update. Fix the underlying cause
rather than skipping the check.

Required TOML files must parse before task filtering runs, so `--only
diagnostics` cannot bypass syntax errors (see
[Loading and reload behavior](../guides/configuration-basics.md#loading-and-reload-behavior)).
Each finding prints its severity, source, item, diagnostic code, and message so
you can jump straight to the offending declaration. For missing tracked files
on disk rather than declaration conflicts, run
[Symlink sources](symlink-sources.md).

## Run the check

```sh
dotfiles check --only diagnostics
```

Resolve each reported finding in its source file and rerun. For combined source
and analyzer checks, see
[CLI validation](../development/testing.md#cli-validation).
