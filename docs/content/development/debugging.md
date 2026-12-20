---
title: Debugging
description: Reproduce a CLI problem safely, find its owning layer, and turn the diagnosis into a focused regression.
---

# Debugging

To repair a failed installation, start with [Troubleshooting](../guides/troubleshooting.md).
To investigate a CLI bug, [read the original run](#read-an-existing-run-without-repeating-it)
and identify the first wrong decision. Repeating an update on the machine
can destroy the state that explains the failure.

If a task is missing, compare the selected graph with the declarations.
If the plan or result is wrong, [locate the responsible code](#locate-the-failing-boundary)
and [reproduce the decision in a fixture](#reproduce-the-behavior-in-a-test).

## Confirm the inputs

Note the exact command, exit code, CLI version, OS, profile, and active
overlay. Make sure you know whether you're running uncommitted local source or
the cached release binary behind your installed launcher (wrappers can download
or reuse a release binary instead of compiling your latest edits).

From `cli/`, inspect your current source directly without applying anything:

```sh
cargo run --locked --profile ci -- --version
cargo run --locked --profile ci -- --help
```

For a missing task, compare discovery with the command graph. From `cli/`,
use the same profile, overlay, and filters as the failing run. This example
inspects the base profile and expands the dependencies of Symlinks:

```sh
cargo run --locked --profile ci -- list --root .. -p base
cargo run --locked --profile ci -- list --root .. -p base --all
cargo run --locked --profile ci -- graph up --root .. -p base -o symlinks --with-deps
```

- **Only in the full list:** check the platform, whether `CI` is set, and
  which declarations survived profile filtering. The default list hides
  tasks it can rule out without inspecting live prerequisites.
- **In neither list:** check command registration, task visibility, and
  overlay script discovery. The full list still excludes internal tasks.
- **In the graph but not running:** look for `filtered` or `skipped` beside
  the selector. For selected tasks, inspect the original run for applicability,
  blocked dependencies, missing tools, or elevation decisions.

These commands don't probe runtime prerequisites or save your choices.
Keep private overlay data out of shared bug reports.

## Locate the failing boundary

Trace the first real failure rather than the last blocked task; fixing a
downstream consumer only hides an unmet upstream prerequisite.

| What failed? | Start with |
|---|---|
| Argument parsing or a missing option | [app/cli.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/cli.rs), [app/cli_opts.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/cli_opts.rs), and CLI parser tests |
| Decoding, categories, or conflicting declarations | [app/config/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/app/config/) and the domain's decoder |
| A missing or unexpectedly selected task | The command's task list, [app/catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs), and command tests |
| A task waiting or running too early | Its dependency edges, runtime requirements, and engine scheduler tests |
| A wrong file, setting, or package decision | The domain resource's discovery and apply methods |
| A spawn error, timeout, or unexpected exit interpretation | The caller's checked/unchecked executor contract and [infra/exec/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/infra/exec/) |
| Correct work with misleading output or exit status | Task result accounting, [infra/logging/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/infra/logging/), and command outcome tests |
| Different behavior on another OS | Runtime platform/environment adapters, compile-time API gates, and native-platform tests |

Never confuse a failed discovery query with a missing resource: if code
overwrites or installs after an inspection error, fix that branch instead of
retrying. Shared lifecycle bugs belong in `engine/`, while an external tool's
exit-code conventions belong in that tool's domain resource.

## Read an existing run without repeating it

Use the log command printed by the failed run instead of repeating the update.
Use `dot log -l` to find the parent run ID and the ID of the run that
executed the failing task. Set `parent_id` and `run_id` to those IDs:

```sh
dot log --id "$parent_id" --tree
dot log --id "$run_id" --task symlinks -v
```

The tree includes CLI restarts and Windows elevation. If the original run
executed the task, both IDs are the same. Replace `symlinks` with the
failing task's selector. See
[Logs](../guides/everyday-commands.md#logs) for log layout and retention.

Distinguish genuine failures from skipped, blocked, and inapplicable tasks, and
capture the underlying subprocess diagnostic rather than just the summary row.
Sanitize private paths, config values, and tool output before sharing excerpts.

## Reproduce the behavior in a test

Write the reproducer at the lowest layer that exhibits the bug, substituting a
temporary home, repo, environment, and mock executor for host state (see
[Writing tests](writing-tests.md) for fixture helpers and suite conventions).

When a subprocess response causes the bug, mock that exact command, checked
mode, exit code, and output (an always-succeeding mock can't expose a broken
error path). For filesystem bugs, reproduce the exact condition: missing vs.
unreadable, regular file vs. symlink, or managed vs. foreign target.

Run the targeted test binary from `cli/`:

```sh
cargo test --locked --profile ci --test integration list_command:: -- --list
cargo test --locked --profile ci --test integration list_command::list_hides_empty_configuration_and_all_restores_the_catalog -- --exact --nocapture
```

Use the full test name from the listing, including its module, and verify
that one test ran. Assert on filesystem state, executed commands, task
results, and visible diagnostics rather than leaving temporary print debugging
behind.

### Panics and debugger builds

For panics, enable backtraces for that single command:

<PlatformCommands>
<template #linux>

```sh
RUST_BACKTRACE=1 cargo test --locked --profile ci --test integration up_command
```

</template>
<template #windows>

```powershell
$previous = $env:RUST_BACKTRACE
try {
    $env:RUST_BACKTRACE = '1'
    cargo test --locked --profile ci --test integration up_command
} finally {
    $env:RUST_BACKTRACE = $previous
}
```

</template>
</PlatformCommands>

Backtraces help diagnose panics. Returned errors still need context.
If stack frames lack symbols, enable debug info for the Cargo profile you
actually ran. For the CI profile above, set `CARGO_PROFILE_CI_DEBUG`, not
the development or test equivalent. See [Builds and debugging](contributing.md#builds-and-debugging).
Remove temporary debug logs and check snapshot diffs before committing.

## Verify the fix, not just the symptom

Confirm the reproducer fails before your fix and passes afterward, and add a
companion preservation or error-path test that guards against unsafe shortcuts
(such as treating query failures as absence).

Then run the broader local checks from
[Choosing coverage](testing.md#choosing-coverage), keeping in mind that native
process, registry, symlink, and permission paths still require validation on
their target OS. To verify that a bug fix catches subtle regressions, continue
to [Mutation testing](mutation-testing.md), and check
[Writing documentation](writing-documentation.md) when user-facing behavior or
flags change.
