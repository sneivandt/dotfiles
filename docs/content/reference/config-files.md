---
title: Config files
description: Check required conf TOML files in the main repository before updates and distinguish missing files from configuration parsing failures.
---

# Config files

This check looks for the [required TOML files](configuration-files-and-paths.md#files-and-paths)
in the main checkout and warns if the `hooks/` directory is missing.
It doesn't check whether the declarations make sense together.

| Task detail | Value |
|---|---|
| Selector | `config-files` |
| Commands | `check` |
| Scope and tools | Main checkout |
| Task dependencies | None; configuration loads before task selection |
| Implementation | [app/validation/checks.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/validation/checks.rs) |

## What it checks

The main checkout needs every required file, even on platforms where its
task doesn't run. An unused file can be empty. A private overlay can omit
files it doesn't need.

Configuration loads before task selection. If a missing file stops startup,
restore the tracked version first. Selecting this check can't bypass the
loader. Don't copy a private overlay file into the public checkout.

## Run the check

```sh
dot check -o config-files
```

For conflicting declarations, use [Config diagnostics](config-diagnostics.md).
For missing application files, use [Symlink sources](symlink-sources.md).
