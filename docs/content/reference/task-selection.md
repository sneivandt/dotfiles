---
title: Task selection
description: Match task selectors, expand prerequisites with --with-deps and check which exclusions take priority during an update, removal or check.
---

# Task selection

Filters select **whole tasks**, not individual packages, links or files.
The [profile and platform](profile-resolution.md#category-sections) still
determine which declarations each task sees. Filtering normally happens
after [configuration loads](configuration-files-and-paths.md#loading-and-reload-behavior).

## Task filters

| Option | Where it applies |
|---|---|
| `-o`, `--only "$selectors"` | Select tasks for updates, removals, checks, or dependency graphs |
| `-s`, `--skip "$selectors"` | Exclude tasks from those selections |
| `--with-deps` | With `--only`, include required and ordering dependencies in updates or update graphs |

Separate selectors with commas or repeat the flag. For example,
`-o symlinks,git-hooks` and `-o symlinks -o git-hooks` select the same tasks.
Use the **Selector** column from `dot list`, not the display name.
Matching ignores case and treats punctuation and whitespace as separators.
Partial, unknown, and ambiguous selectors are errors.

## Selection order

1. Start with the named tasks, or all tasks for that command if you omit
   `--only`. Update, removal and validation have [different task sets](task-reference.md).
2. With `--with-deps`, follow both required and ordering dependencies,
   including their own predecessors. This can add package installation or Git sync.
3. Apply `--skip` last. It can exclude an explicitly requested task or
   one added by expansion. An empty selection is an error.

For example, compare these [graphs](task-discovery.md#dependency-graphs):

```sh
dot graph up -o path
dot graph up -o path --with-deps
dot graph up -o path --with-deps -s launcher
```

PATH stays selected in all three. Launcher changes from `filtered` to
`dependency` to `skipped`. Excluding a prerequisite doesn't exclude its
dependents. On execution the CLI warns about omitted required tasks and
assumes they succeeded. It doesn't verify that assumption for you.

## Git sync and startup

`--no-git-sync` keeps the repository task out of an update even when
expansion would add it. Combining it with an explicit `--only repo` is
an error. Neither filters nor this flag disable [CLI self-update](wrapper-and-self-update.md#cli-self-update).

Selecting just `repo` with no skips is a [recovery exception](repository.md#sync-with-broken-configuration):
it can run without a profile or valid TOML. A graph still needs both.
