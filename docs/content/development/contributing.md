---
title: Contributing
description: Find the right place for a change, set up the pinned toolchain, and follow the contribution and verification workflow.
---

# Contributing

For a package, service, or application preference, edit the
[owning files](#2-find-the-owning-files). You usually don't need Rust.
For a change to how dotfiles interprets or applies those files, start
with the CLI's [development setup](#development-setup).

| What do you need to do? | Guide |
|---|---|
| Check the working tree and prepare a patch | [Contribution workflow](#contribution-workflow) |
| Check project direction and trade-offs | [Design decisions](design-decisions.md) |
| Understand execution boundaries | [Architecture](architecture.md) |
| Implement a new kind of managed state | [Adding a task](adding-a-task.md) |
| Maintain custom Arch PKGBUILD recipes | [Custom package recipes](custom-package-recipes.md) |
| Explain a feature or maintain its reference | [Writing documentation](writing-documentation.md) |
| Choose and run existing checks | [Testing](testing.md) |
| Design a regression and its fixtures | [Writing tests](writing-tests.md) |
| Trace an unexpected result to its cause | [Debugging](debugging.md) |
| Check whether a test catches a fault or replay a surviving mutant | [Mutation testing](mutation-testing.md) |
| Run pre-push verification and hook checks | [Pre-push verification](pre-push-verification.md) |
| Understand CI and publication | [CI and releases](ci-and-releases.md) |

## Contribution workflow

### 1. Check the starting point

```sh
git status --short --branch
git diff --stat
git diff --cached --stat
```

Leave unrelated local edits untouched. Keep in mind that your checkout may be
the live source of home-directory symlinks, so editing files under `symlinks/`
can affect running applications right away. Always edit tracked sources rather
than installed copies.

Use [read-only discovery](debugging.md#confirm-the-inputs) to inspect task
selection and [isolated fixtures](writing-tests.md#confine-every-writable-path)
to test changes. Don't run an update or removal against your development
machine as a test. Even a dry-run can save profile and overlay choices,
write logs, and execute overlay scripts.

### 2. Find the owning files

| What is changing? | Start here |
|---|---|
| Application configuration | The application's directory under [symlinks/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/) |
| Packages, links, settings, or services | The matching file under [conf/](https://github.com/sneivandt/dotfiles/tree/main/conf/); see [Configuration](../reference/configuration-files-and-paths.md) |
| Administrator-owned file content | [system/](https://github.com/sneivandt/dotfiles/tree/main/system/) and [conf/system-files.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/system-files.toml) |
| Command parsing and options | [app/cli.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/cli.rs) and [app/cli_opts.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/cli_opts.rs) |
| Command behavior | [app/commands/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/app/commands/) |
| Static update and remove tasks and dependencies | [app/catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs) |
| Validation tasks | [app/commands/check.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/check.rs) |
| How one kind of state is applied | Its module under [domains/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/domains/) |
| Process, filesystem, or output mechanics | [infra/](https://github.com/sneivandt/dotfiles/tree/main/cli/src/infra/) |
| Custom Arch package recipes | [packages/](https://github.com/sneivandt/dotfiles/tree/main/packages/) and [Custom package recipes](custom-package-recipes.md) |
| Documentation content or site | [Documentation](#documentation), with website sources in the [site maintenance README](https://github.com/sneivandt/dotfiles/blob/main/docs/README.md) |
| Hooks or automation | [Git hooks](#git-hooks) and [CI and releases](ci-and-releases.md) |

Read the closest existing implementation before inventing a new abstraction.
For application preferences, start with the guide for that tool, such as
[Shells](../guides/shells.md) or [Visual Studio Code](../guides/visual-studio-code.md); for desktop and
session files, start with [Arch desktop](../guides/arch-desktop.md). For Rust
work in unfamiliar areas, [Architecture](architecture.md#repository-layout)
maps each responsibility to its owning layer.

### 3. Make and test the change

Keep desired-state changes declarative. For CLI behavior changes, keep the
configuration, implementation, task wiring, regression tests, and docs
together in the same patch, and avoid unrelated cleanup that clutters the diff.

Test observable failure modes, not only the happy path. State-changing code
should cover repeat runs (idempotency), previews, missing prerequisites, and
partial failures where relevant. Test removal only for tasks that actually
support it. Removal isn't a universal undo command.

### 4. Review, commit, and verify the push

Choose targeted checks using [Choosing coverage](testing.md#choosing-coverage).
Before committing, review your diff for unintended side effects, private data,
generated artifacts, and stale examples. Stage explicit paths or hunks and
check `git diff --cached`, since the [commit hooks](#git-hooks) inspect the
staged index rather than your working tree.

Make sure your local checks cover the
[committed inputs](pre-push-verification.md) rather than unstaged edits. You
can reuse passing results when none of their inputs changed; the pre-push
coordinator is an optional conservative helper rather than a mandatory second
gate. Fix any local failures and note anything deferred to CI. Keep commit
hooks lightweight. After pushing, monitor the exact commit's
[CI run](ci-and-releases.md#reading-a-run) (including informational failures)
and any required publication step before considering the change shipped.

## Development setup

You only need this setup for Rust CLI changes or local source builds. Editing
application preferences or guide prose doesn't require compiling the CLI; see
[Choosing coverage](testing.md#choosing-coverage) for what to run instead.

Install Git, rustup-managed Rust/Cargo, and native build tools for the
CLI's C dependencies: `base-devel` and `pkgconf` on Arch, or the
C++ build tools and Windows SDK requested by the Rust installer for Windows
MSVC builds.

Run Cargo through rustup from `cli/` so it picks up the pinned toolchain.
Before a large build in a worktree, check the
[validation cache](pre-push-verification.md#validation-cache).

```sh
cd cli
cargo run --locked --profile ci -- --help
```

This runs your local checkout directly. Avoid testing Rust edits through the
bootstrap wrappers, which can download a release or run a cached binary
instead.

### Selecting the pinned toolchain

Run Cargo and the Rust compiler through rustup from the CLI directory. There, rustup reads
[rust-toolchain.toml](https://github.com/sneivandt/dotfiles/blob/main/cli/rust-toolchain.toml)
and installs any missing components or targets:

```sh
cd cli
rustup show active-toolchain
rustc --version
```

Verify the reported toolchain matches the pinned version before running
checks (system-packaged Rust toolchains can ignore it). Configure your editor
to use the same toolchain and restart rust-analyzer after switching.

The MSRV declared in
[Cargo.toml](https://github.com/sneivandt/dotfiles/blob/main/cli/Cargo.toml)
is a separate compatibility target rather than the compiler for day-to-day
development. If a required compiler or component is unavailable locally, note
the missing coverage instead of substituting a different version.

### Builds and debugging

Use `cargo build` and `cargo test` for fast edit-compile loops, or `--profile ci`
to match CI verification. Local profiles keep incremental compilation, debug
assertions, and overflow checks while omitting debug symbols to save time and
disk space.

To re-enable debug symbols for a Linux build:

```sh
CARGO_PROFILE_DEV_DEBUG=2 cargo build --locked
```

Match the environment variable to Cargo's active profile:
`CARGO_PROFILE_TEST_DEBUG` for plain `cargo test`, or
`CARGO_PROFILE_CI_DEBUG` for the `--profile ci` commands shown in
[Panics and debugger builds](debugging.md#panics-and-debugger-builds). From
`cli/`, enable debug info for a single CI-profile test run. The PowerShell
example restores the previous value so later commands don't inherit it:

<PlatformCommands>
<template #linux>

```sh
CARGO_PROFILE_CI_DEBUG=2 cargo test --locked --profile ci --test integration up_command::
```

</template>
<template #windows>

```powershell
$previousDebug = $env:CARGO_PROFILE_CI_DEBUG
try {
    $env:CARGO_PROFILE_CI_DEBUG = '2'
    cargo test --locked --profile ci --test integration up_command::
} finally {
    $env:CARGO_PROFILE_CI_DEBUG = $previousDebug
}
```

</template>
</PlatformCommands>

Use `line-tables-only` instead of `2` if you only need file and line numbers
in backtraces. Changing debug settings rebuilds affected crates.

Install optional analyzers only for the checks you plan to run; see the
[fast local sequence](testing.md#fast-local-sequence) for their prerequisites.

### Source builds

To build and run the local checkout through a wrapper instead of downloading a
release, pass `--build`. After installing the build prerequisites, run this
from the repository root to print the version without applying any configuration:

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh --build --version
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 --build --version
```

</template>
</PlatformCommands>

The wrapper uses the `dev-opt` profile and runs Cargo's
output directly, even with a custom target directory. It doesn't replace
your downloaded binary.

Build mode lasts one invocation. Include `--build` each time you want the
source build, whether you use a wrapper or the installed launcher. Otherwise
you get the cached or downloaded release. For everyday Rust development,
run Cargo directly from `cli/`.

## Change checklists

### Config-backed state

When changing an existing field or category, update the TOML data and add a
focused regression test, keeping conditional symlinks aligned with categories.
For a brand-new configuration section, follow
[Add configuration only where needed](adding-a-task.md#add-configuration-only-where-needed)
for typed decoding, inventory registration, validation, and fixtures. Document
schema details on the owning [task reference page](../reference/task-reference.md)
and shared loading rules in
[Validation and reloading](../reference/configuration-files-and-paths.md#validation-and-reloading).

### Tasks and workflows

Follow [Adding a task](adding-a-task.md) end to end: pick resource vs.
operation ownership, define applicability and requirements, wire command
membership and dependencies, and write the reader-facing contract. See
[Architecture](architecture.md) for why those boundaries exist and
[Writing tests](writing-tests.md) for isolated lifecycle and scheduler
regressions.

### Platform-specific changes

Use runtime capabilities and injected adapters for platform branching, keeping
compile-time `cfg` gates only around platform-specific APIs so other targets
still compile. Keep tests free of process-global mutations, real package
managers, and live elevation.

Remember that cross-compiling for Windows doesn't exercise Windows runtime
behavior; see [Platform coverage parity](testing.md#platform-coverage-parity).

## Git hooks

The scripts in [hooks/](https://github.com/sneivandt/dotfiles/tree/main/hooks/)
validate staged changes before committing. They are separate from the shared
[personal Git templates](../guides/security-and-trust.md#git-templates) and
complement rather than replace pre-push validation and CI.

Review `git diff --cached`, then commit as usual. To run the staged checks
without committing:

```sh
sh hooks/pre-commit
```

The hook runs the sensitive-pattern scanner on added staged lines, then runs
checks matching what you staged:

| Staged change | Default check |
|---|---|
| Rust source, Cargo inputs, or compiler pin | Whole-crate formatting and host Clippy using the staged toolchain pin, plus wildcard dependency guards |
| Config, scripts, structured files, wrappers, docs, skills, or workflows | Fast staged guards matching the changed paths (typed config validation, installed linters such as ShellCheck, PSScriptAnalyzer, Ruff, Luacheck, `qmllint`, and `actionlint`, structured file checks, wrapper parity, doc links, skill metadata, and workflow contracts) |
| Heavier cross-file checks (`config_drift`, `cargo-deny`, full Rust tests, Linux wrapper tests) | Opt-in via `DOTFILES_HOOKS_FULL=1` |

Hooks never stage fixes or stash edits for you, so fixing a working-tree file
without restaging it will still fail on the index. Missing tools are skipped
rather than treated as passes. See
[Staged hook checks](pre-push-verification.md#staged-hook-checks) for optional
full guards and scanner maintenance.

### Installation and removal

See the [Git hooks task](../reference/git-hooks.md) for hook destinations,
ownership records, previewing installation, and removal. Back up any existing
custom hooks before installing, and keep each managed hook's ownership record
next to it.

### Diagnosing a rejected commit

Start by comparing `git diff` against `git diff --cached`. For formatting
failures, run `cargo fmt` in `cli/`, inspect the diff, and restage the
intended lines. A build error that happens only in the hook usually means the
staged index is missing a file or dependency you edited in the working tree.
If the hook doesn't fire at all, check the configured hooks path, filename,
and Unix executable bit.

Inspect sensitive-pattern matches locally: remove and rotate real secrets
immediately, and never paste raw findings into logs or issues. Narrow scanner
allowlist exceptions require synthetic regression tests. Reserve
`git commit --no-verify` for reviewed recovery from a broken check, never to
bypass a real secret finding.

## Documentation

Update the guide that owns the reader's question rather than duplicating an
explanation in a second place: everyday commands in
[Everyday commands](../guides/everyday-commands.md), exact command behavior
and shared configuration rules in the [CLI reference](../reference/cli-reference.md), and task-specific
behavior on each [task reference page](../reference/task-reference.md).

Read [Writing documentation](writing-documentation.md) for style, examples,
verification, and task-page structure, and the
[site maintenance README](https://github.com/sneivandt/dotfiles/blob/main/docs/README.md)
for local preview, build checks, and publishing.
