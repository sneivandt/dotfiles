---
title: Mutation testing
description: Run focused local cargo-mutants mutation testing against a committed source range, replay hosted survivors, and clean up generated artifacts.
---

# Mutation testing

Mutation testing introduces temporary faults into Rust source to verify that
tests catch flipped branches, dropped errors, and broken previews. Run it
locally when it adds meaningful confidence for safety-critical or failure-path
changes, or when fixing a surviving mutant; see the
[decision table](testing.md#focused-mutation-testing) for when to use it.

When a mutant reports `MISSED`, add a test assertion that passes on the real
code and fails on the mutation (or verify the mutant is equivalent). Survivors,
timeouts, and tooling errors all fail the run. Neither normal `cargo test` nor
`tests/check.py --all` runs mutations, and the
[on-demand workflow](ci-and-releases.md#on-demand-mutation-testing) runs
independently of push CI and releases.

## Prerequisites and baseline

Install cargo-mutants 27.1.0 to match CI. If cargo-nextest is on PATH,
the runner uses it automatically to stop tests at the first failure.
It's optional locally. CI uses version 0.9.152. Pass `--test-tool cargo`
to use Cargo's own test runner instead.

Use the pinned Rust toolchain on the native filesystem for the OS under
test. Linux and Windows mutations exercise different behavior.

The runner uses the incremental mutants profile so
repeated in-place edits reuse unchanged crates.

For a hosted mutation failure, open the **Mutation: Results** summary (or
download its `mutation-summary` artifact), note its base and tested SHAs, and
copy the focused replay commands. After fixing a survivor, rerun against the
same `ORIGINAL_BASE_SHA` even if you only edited tests.

For a local change not yet in CI, commit your source and tests and use the
base SHA from `pre-push.py --plan` (see
[Implementation and mixed patches](pre-push-verification.md#implementation-and-mixed-patches)).

Start from a clean working tree so any leftover edit from an interrupted
in-place run is easy to spot with `git diff`. If you need to reproduce an older
tested commit without switching your current checkout, you can optionally run
these commands in a separate detached Git checkout.

## Select and run the mutations

From the repository root, select the affected mutants using the recorded full
`ORIGINAL_BASE_SHA` (or `--all-source` if the hosted report noted no passing
baseline):

<PlatformCommands>
<template #linux>

```sh
python3 -B .github/workflows/scripts/select-mutations.py --base ORIGINAL_BASE_SHA
```

</template>
<template #windows>

```powershell
python -B .github/workflows/scripts/select-mutations.py --base ORIGINAL_BASE_SHA
```

</template>
</PlatformCommands>

On Linux, paste the focused replay command from the report to check one mutant,
or drop `--exact` and its argument to replay the whole slice. For example, to
replay process-execution mutants with their bounded test target:

```sh
python3 -B .github/workflows/scripts/run-mutations.py run process
```

For an `AccessRegistry::try_acquire` mutation that always returns `None`,
use `run registry` rather than `run liveness`. The registry test checks
acquisition directly, without waiting for a nested scope that can never start.

To run the full platform slice, use the native filesystem for that platform:

<PlatformCommands>
<template #linux>

```sh
python3 -B .github/workflows/scripts/run-mutations.py run linux
```

</template>
<template #windows>

```powershell
python -B .github/workflows/scripts/run-mutations.py run windows
```

</template>
</PlatformCommands>

On Linux, use `run linux-lib` or `run linux-app` for just the library
(`--lib`) or CLI/integration slice.

Because replay commands mutate files in place, inspect `cli/mutants.out` for
survivors, timeouts, and tool errors and copy out anything you want to keep
before starting another run (which rotates that directory). If a focused replay
says the mutation description changed, re-select from the same
`ORIGINAL_BASE_SHA` and rerun the broader slice.

## Clean up generated artifacts

Selection and replay write untracked files under `cli/` (`cli/mutants.diff`,
`cli/mutation-plan.json`, and `cli/mutants.out*`). Before committing, check
that no interrupted mutation edit remains and remove the generated artifacts:

```sh
git status --short
git diff
rm -rf cli/mutants.diff cli/mutation-plan.json cli/mutants.out cli/mutants.out.old
```

Before pushing the cleaned-up branch, continue to
[Pre-push verification](pre-push-verification.md), or read
[CI and releases](ci-and-releases.md#on-demand-mutation-testing) for how
on-demand runs accumulate diffs, shard work, and exclude native code.
