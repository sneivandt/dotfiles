# Dotfiles agent instructions

Before proposing a behavior change, check the relevant
[design decisions](docs/content/development/design-decisions.md). If revisiting
one, explain the problem it causes and what changing it would cost.

## Protect the workstation

- Home symlinks may point into this checkout. Edit tracked sources and account
  for automatic reloads. Use isolated fixtures for verification.
- A code change alone does not authorize running `dotfiles update` or
  `dotfiles remove` on the host, changing packages, deploying plugins,
  restarting the desktop, or performing privileged operations.
- Even dry-run can inspect the host, write logs, persist profile and overlay
  selections, and execute private overlay scripts.
- Keep private overlay content, credentials, and unsanitized logs out of public
  files and remote requests.
- Get explicit permission before deleting worktrees, toolchains, or saved
  agent artifacts.

## Implementation

- Declare state in `conf/` and manage content in `symlinks/` and `system/`.
  Wrappers bootstrap and forward arguments. Rust owns command semantics.
- Keep [Rust modules and dependencies lean](docs/content/development/design-decisions.md#lean-rust-layout-and-minimal-dependencies).
- Failed discovery is never evidence of absence.
- Wire static update/remove tasks and cross-domain dependencies in
  [app/catalog.rs](cli/src/app/catalog.rs). Dependencies determine order,
  regardless of list position.
- [Update the owning guide](docs/content/development/writing-documentation.md)
  when a change affects what readers need to know or do.

## Validation and delivery

- Choose [focused checks](docs/content/development/testing.md#choosing-coverage)
  for the committed diff, including [local mutations](docs/content/development/testing.md#focused-mutation-testing)
  where warranted. Distinguish local results from coverage deferred to CI.
- Check the [validation cache](docs/content/development/pre-push-verification.md#validation-cache)
  before full validation or a large Rust build in a worktree.
- An unqualified push request from `main` means push directly to `origin/main`.
  Stage explicit task paths, preserve unrelated work, refresh the destination,
  and verify every outgoing commit belongs to the task.
- Follow the [CI monitoring procedure](.agents/skills/ci-cd-patterns/SKILL.md#after-pushing)
  through aggregate CI completion for the exact pushed commit.
