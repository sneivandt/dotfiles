---
title: Validation and loading
description: Check TOML configuration errors, find out why inactive categories fail validation, and see when dotfiles reloads files after repository updates.
---

# Validation and loading

Dotfiles checks the [configuration files](configuration-files-and-paths.md#files)
even when you select just one task. A typo in a package declaration can
therefore block a home link update.

## Validation

Use `dot check` to catch configuration problems, missing files, broken
link sources, and invalid local APM packages. Configuration warnings fail
the diagnostics check. Without APM, the plugin check skips.

A passing check doesn't mean a destination is free or the app is installed.
[Inspect one path](../guides/everyday-commands.md#inspect-a-managed-path) or
[preview a task](../guides/everyday-commands.md#select-tasks) to check the machine.
If you're changing the Rust loader or configuration schemas, also run
[CLI validation](../development/testing.md#cli-validation).

## Loading and reload behavior

Updates, removals, and checks normally load every required TOML file before
selecting tasks. Narrowing the task list won't get you past a syntax error
or conflicting declarations in another file.

The one recovery exception is `dot -o repo` (with no
other selectors or skips), which can sync the checkout without a profile or
a successful configuration load. Use it to pull down an upstream fix for broken
configuration while still preserving Git's readiness and safety checks (see
[Repository](repository.md#what-it-does)).

When a normal update pulls new commits during repository sync, the CLI reloads
the updated configuration before running later tasks; see the
[reload boundary](../development/architecture.md#repository-updates-are-a-reload-boundary).

### Unknown keys are errors

Misspelling `symlinks` as `symlink` stops configuration from loading.
Dotfiles checks keys and value types even in inactive categories, so Linux
also catches typos in the Windows section.
