---
title: Task discovery
description: Compare dot list and dot graph, interpret dependency labels, and read JSON or tab-separated task and graph output.
---

# Task discovery

Use `dot list` to find public selectors and `dot graph` to see which
tasks wait for others. Neither runs tasks, saves selections or predicts
changes. Both need valid configuration and a [profile](profile-resolution.md).
An explicit [linked-worktree overlay](overlay-resolution.md#linked-worktrees-and-read-only-overlays)
can still require confirmation.

## Task discovery output

```sh
dot list
dot list --all
dot list --format json
```

The default table groups tasks by command and sorts each group by selector.
It hides tasks ruled out by platform, configuration or the CI environment.
Neither view tests installed tools. A listed task can still skip at runtime.

| Option | Effect |
|---|---|
| `--all` | Include inactive tasks in the list. Not available for graphs. |
| `--graph "$command"` | `dot list --graph "$command"` is the older spelling of `dot graph "$command"`. |

## Dependency graphs

Choose `dot graph up`, `dot graph rm` or `dot graph check`.
[Task filters](task-selection.md) work on graphs, not on the ordinary list.
To model an update that skips Git sync, exclude the repository task from
the graph. For example, this models `dot -n -o git-hooks --with-deps --no-git-sync`:

```sh
dot graph up -o git-hooks --with-deps -s repo
dot graph up -o git-hooks --with-deps -s repo --format json
```

The graph prints one block per task in dependency order, including
internal tasks you can't select directly. Filters label excluded tasks
instead of hiding them. A selected task still appears in the graph if the
platform or active declarations make it inapplicable. Use the ordinary list
to see which public tasks pass those checks.

| Selection | Meaning |
|---|---|
| `default` | Included without an explicit `--only` |
| `requested` | Named by `--only` |
| `dependency` | Added by `--with-deps` |
| `filtered` | Outside the requested selection |
| `skipped` | Explicitly excluded by `--skip`, not a runtime result |

`requires <-` means a predecessor must succeed. `after <-` waits without
inheriting failure. See [Read an expanded graph](task-reference.md#read-an-expanded-graph)
for a before-and-after example.

The graph shows declared dependencies, not which waits a readiness check
can waive at runtime.

## JSON and TSV

`--format json` returns an array of objects. Both commands include
`selector` and `task` (strings) for the selector and display name.
The remaining fields depend on the command:

| Field | Type and meaning |
|---|---|
| `commands` | List only: array of command names (`up`, `rm`, `check`). Each selector appears once. |
| `blocking`, `after` | Graph only: arrays of predecessor selectors, empty if none |
| `internal` | Graph only: boolean, true for a task you can't select directly |
| `selection` | Graph only: one of the five selection strings above |

For example, the Git hooks entry from `dot list --format json` combines
two commands in one object:

```json
[{"selector":"git-hooks","task":"Git hooks","commands":["up","rm"]}]
```

These are the Git hooks and repository entries from the
filtered graph above, shown without unrelated tasks:

```json
[
  {"selector":"repo","task":"Repository","internal":false,"blocking":[],"after":[],"selection":"skipped"},
  {"selector":"git-hooks","task":"Git hooks","internal":false,"blocking":[],"after":["repo"],"selection":"requested"}
]
```

`--format tsv` omits the header. Lists write selector, task and commands
(joined with a comma and space). Graphs write selector, task, blocking,
after, internal and selection. Each predecessor column uses commas without
spaces. Keep empty columns when splitting on tabs.
