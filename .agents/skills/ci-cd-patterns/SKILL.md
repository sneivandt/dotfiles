---
name: ci-cd-patterns
description: >
  Use for GitHub Actions workflows and scripts, release assets, action pins,
  CI gates, and post-push monitoring. Use mutation-testing for mutant
  selection, failures, or replay and git-hooks-patterns for staged checks.
---

# CI and releases

## Workflow changes

- Pin external actions to full SHAs with release tags in comments. Preserve
  active main runs and non-cancelling publisher concurrency.
- Update [classification](../../../.github/workflows/scripts/classify-ci-changes.py)
  and job conditions together. Keep `ci-success` under `always()` with every
  gating dependency. Distinguish intended skips from failure and cancellation.
  Exclude informational jobs and on-demand mutations.

## After pushing

- Monitor aggregate CI and selected CodeQL checks for the exact pushed SHA
  through completion. Report the SHA, run URL, and any blocker. Never launch
  or wait for on-demand mutations on ordinary pushes.
- If a newer push cancels the run, report that and follow the successor
  after confirming it contains the requested commits.
- Follow Pages and release workflows after successful CI. Verify deployment of
  the tested site artifact or confirm a deliberate skip. For a release, verify
  the tag target, expected assets, and checksums.

## Publisher safeguards

- Verify a successful same-repository push to main before granting credentials.
  Keep untrusted code and event text out of privileged shell execution.
- Track [publication](../../../docs/content/development/ci-and-releases.md#documentation-publishing)
  independently for site and binary inputs. Even a skill-only push can pick up
  unpublished changes. Pages must use the exact CI run's artifact and reject
  superseded builds.
- Resolve release version and source SHA once. Preserve checksums, attestations,
  asset names, and `vYYYY.MM.DD-N` ordering for
  [wrappers and installed clients](../self-update/SKILL.md).
