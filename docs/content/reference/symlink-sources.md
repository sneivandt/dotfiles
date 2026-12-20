---
title: Symlink sources
description: Check symlink sources and permission paths across active and inactive categories, expand supported globs, and diagnose missing tracked files.
---

# Symlink sources

This check catches missing link sources and permission paths, even in
categories the current machine doesn't select. A Linux run can therefore
flag a missing Windows configuration file.

| Task detail | Value |
|---|---|
| Selector | `symlink-sources` |
| Commands | `check` |
| Scope and tools | Declared link and permission sources, including inactive categories |
| Task dependencies | None; configuration loads before task selection |
| Implementation | [app/validation/checks.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/validation/checks.rs) |

## What it checks

- **[Symlinks](symlinks.md#configuration):** Expands [glob patterns](symlinks.md#glob-patterns)
  and inspects each source in the checkout or overlay that declared it.
  An overlay replacement doesn't exempt the original source from this
  check. An installed home file can't stand in for a missing link source.
- **[File permissions](file-permissions.md#configuration):** For a path
  covered by a declared link, checks the corresponding source, including
  paths inside a linked directory. If an overlay replaces the exact link
  target, the permission path must exist in the overlay source. For other
  paths not covered by a link, an existing entry under either `symlinks/`
  tree or in the current home can satisfy the check.

A pass doesn't prove that every file is tracked by Git, that home destinations
are free, or that installed permissions match. To inspect the machine,
preview [Symlinks](symlinks.md) or [File permissions](file-permissions.md).

## Run the check

```sh
dot check -o symlink-sources
```

Fix any missing paths in the declaration or source tree and rerun, or run
[CLI validation](../development/testing.md#cli-validation) to include
declaration diagnostics and required-file checks.
