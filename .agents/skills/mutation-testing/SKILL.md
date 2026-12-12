---
name: mutation-testing
description: >
  Use for failed Mutation Testing runs, survivor and timeout triage,
  exclusions, focused local mutations, and range replay. Workflow permissions
  and action pins belong to ci-cd-patterns.
---

# Mutation testing

Use [focused mutation selection](../../../docs/content/development/testing.md#focused-mutation-testing)
and the [replay procedure](../../../docs/content/development/mutation-testing.md).
The runner mutates files in place. Protect unrelated edits and existing reports.

## Triage

- Start with `mutation-summary` for the original range, exact replays, and
  missing shards. Retrieve `mutation-inputs` for the plan and individual shard
  artifacts when details are missing.
- For real survivors, assert the observable result and affected or preserved
  state. Simplify equivalent code before considering a justified narrow
  exclusion. A timeout still needs investigation or a bounded `FOCUSED` target.
- In [run-mutations.py](../../../.github/workflows/scripts/run-mutations.py),
  check Linux exclusions against Windows file and pattern selection so
  native code retains coverage.

## Verification

Selection uses committed HEAD. Keep the original source base even after
test-only fixes, or use `--all-source` if no baseline existed. Zero selected
mutants prove nothing.

For remote or native Windows verification, replay the original range through
[mutation.yml](../../../.github/workflows/mutation.yml) with explicit
`mutation_base` to preserve the baseline. Follow **Mutation: Results** and
verify every selected shard completed without survivors, timeouts, or errors.
