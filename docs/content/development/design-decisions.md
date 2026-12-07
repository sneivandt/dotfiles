---
title: Design decisions
description: Intentional trade-offs, scope boundaries, and maintenance guardrails that steer what to build, change, or leave alone in this repository.
---

# Design decisions

This page records the deliberate choices that shape this repository. Its job is
to steer future development by making the intended direction explicit before
someone (human or coding agent) proposes a new feature, refactor, or policy
change.

**Before proposing a change that runs against one of these decisions, state
what concrete problem the current choice causes and what would be lost by
changing it.** Treat an established trade-off as a boundary to respect rather
than a defect to smooth away.

For how the Rust CLI enforces these boundaries in code, see
[Architecture](architecture.md). For day-to-day workflow and checks, see
[Contributing](contributing.md).

## Scope and ownership

### Built for one person's machines

**Decision:** This repository is a personal setup for Arch Linux and Windows
machines, not a general-purpose dotfiles manager or cross-distro framework.

**Why:** Scoping the project to the tools, platforms, and defaults actually in
use keeps configuration small, behavior predictable, and tests focused on real
environments. See [About this project](../index.md).

**Trade-offs and guardrails:** External readers are welcome to borrow configs
or fork the repo, but the CLI will not absorb generic abstractions for
unrelated platforms. Avoid proposing multi-user templating engines, plugin
ecosystems, or new package-manager backends (such as `apt`, `dnf`, or
`brew`) unless the owner's machines actually move to them.

### Declarative data over CLI code and thin wrappers

**Decision:** Desired state and application content live in tracked data
(`conf/`, `symlinks/`, `system/`, and `packages/`), the bootstrap wrappers
([dotfiles.sh](https://github.com/sneivandt/dotfiles/blob/main/dotfiles.sh) and
[dotfiles.ps1](https://github.com/sneivandt/dotfiles/blob/main/dotfiles.ps1))
only locate, verify, build, or download the binary and forward arguments, and
the Rust CLI owns all command semantics.

**Why:** Keeping routine preferences in data means adding a package, symlink,
or application setting rarely requires compiling Rust. Keeping wrappers thin
prevents duplicated logic between POSIX shell and PowerShell.

**Trade-offs and guardrails:** Do not add profile resolution, task filtering,
or machine-mutation logic to the wrappers, and do not hardcode personal
application preferences or add a new task in Rust when an existing TOML file or
symlink tree already covers the need.

### Public repo with a private overlay, not a sandbox

**Decision:** Shareable defaults stay in the public repository while personal
identities, work settings, and custom setup scripts live in an external
[private overlay](../guides/private-overlays.md). Overlays replace matching
declarations per entry rather than patching files line by line, and neither
overlays nor `--dry-run` act as a security sandbox.

**Why:** Separating private data keeps the main checkout safe to publish
without maintaining long-lived private branches or burying local overrides in
ignored files.

**Trade-offs and guardrails:** Never commit private overlay content, machine
identifiers, credentials, or raw machine logs to the public repository, tests,
or docs. Keep `conf/scripts.toml` exclusive to overlays (ignored in the main
repo), do not build complex partial-file merge engines for overlay overrides,
and never describe `--dry-run` or overlay layering as isolating untrusted code.

## Update workflow and state semantics

### One broad update by default

**Decision:** `dotfiles update` syncs the checkout (and active Git overlay) and
applies the selected profile's full configuration in one command. When sync
pulls new commits, the CLI reloads the updated configuration before running the
remaining tasks. See [Update](../guides/commands-and-usage.md#update) and the
[reload boundary](architecture.md#repository-updates-are-a-reload-boundary).

**Why:** The normal everyday goal is bringing a machine up to date in a single
step, including updated config files, packages, and system settings. Narrow
controls (`--only`, `--skip`, `--no-repo-update`, `DOTFILES_SKIP_SELF_UPDATE`)
already exist for targeted runs.

**Trade-offs and guardrails:** A default update is intentionally broad and can
upgrade system packages or pull live config changes. Do not split `update` into
mandatory separate sync and apply commands, hide standard profile tasks behind
extra opt-in flags, or remove the mid-run reload boundary that prevents
applying stale configuration.

### Live home symlinks

**Decision:** Managed home paths are live symbolic links pointing directly into
the checkout (or active overlay) rather than copied or rendered files. See
[Symlinks](../reference/symlinks.md).

**Why:** Editing a tracked file under `symlinks/` or pulling a commit makes the
change visible at the home path immediately without another `dotfiles update`,
and `git diff` always reflects what applications read.

**Trade-offs and guardrails:** Keeping links live requires leaving the checkout
in place and remembering that edits can affect auto-reloading applications
immediately. Do not replace symlinks with a copy-on-apply pipeline or template
rendering step; keep materializing copies strictly inside explicit removal.

### Forward-only profiles and explicit removal

**Decision:** Profiles and TOML declarations select what future runs manage,
not what to delete. Switching from `desktop` to `base` or deleting a
declaration stops managing those items without uninstalling packages, removing
links, or reverting settings. `dotfiles remove` is a separate, bounded
capability limited to tasks that can verify ownership safely. See
[Changing profiles or categories](../guides/profiles-and-categories.md#changing-profiles-or-categories)
and [Removing configuration](../guides/configuration-basics.md#removing-configuration).

**Why:** Forward-only selection prevents accidental data loss when testing a
profile or pruning config, and avoids maintaining a fragile local state
database to track every historical install.

**Trade-offs and guardrails:** Retiring configuration takes deliberate cleanup
steps before changing profiles or removing declarations. Do not add automatic
pruning of undeclared items, do not turn `remove` into a universal undo or
rollback command, and do not invent removal behavior for tasks (such as
packages or file permissions) whose pre-dotfiles state is not recorded. Where a
temporary compatibility adapter must mirror an upstream tool's own deployment
inventory (such as the APM Copilot Cowork adapter), keep that ownership tracking
scoped strictly to that tool and document explicit retirement criteria.

### Explicit task selection without implicit dependencies

**Decision:** Passing `--only` runs only the selected tasks without
automatically pulling in their predecessors. Callers opt into dependency
expansion explicitly with `--with-deps`. See
[Select tasks](../guides/commands-and-usage.md#select-tasks).

**Why:** Running a single fast task such as `systemd` or `symlinks` stays fast
and predictable instead of unexpectedly triggering package installs, AUR setup,
or repository syncs.

**Trade-offs and guardrails:** Omitting a prerequisite relies on the caller
knowing the host state, so the CLI warns when required predecessors are
excluded and continues as though they succeeded. Do not make `--only`
auto-expand dependencies by default, and keep `--with-deps` explicit and
inspectable with `dotfiles list --graph update`.

## Safety and system boundaries

### Fail-closed inspection and preserving unmanaged files

**Decision:** Discovery failures and unreadable targets are reported as
`Unknown`, never treated as `Missing`. Existing unmanaged files, directories,
and unrelated links are reported as conflicts rather than overwritten or
merged, and removal refuses to act when ownership is uncertain. Structural
configuration loading rejects unknown TOML keys and invalid declarations across
inactive categories too (while conflict merging runs on active sections, with
inactive Windows registry declarations retained for `check` diagnostics on
non-Windows hosts).

**Why:** A transient probe error, permission issue, or unexpected local file
must never trigger speculative creation, silent clobbering, or deletion of user
data, and strict schema validation catches typos before they fail on another
machine.

**Trade-offs and guardrails:** Conflicts require manual inspection and backup
before retrying, and broken config in an inactive platform section blocks
loading until fixed (with `dotfiles update --only repo` preserved as the
recovery path). Do not add `--force` overwrite flags that clobber conflicting
user files, do not treat failed probes as absence, and do not silently ignore
unknown TOML keys or substitute defaults for invalid input.

### Unelevated main process with narrow elevation

**Decision:** Run `dotfiles` from a normal user account and request elevation
only for tasks that genuinely need administrator privileges. Linux primes
`sudo` only for privileged commands and delegates `/etc` system-file merges to
a scoped privileged helper (`system-file-helper`) inside an atomic staging
directory, while Windows delegates machine-scoped Developer Mode work to a
short-lived UAC-elevated child so home symlinks and `HKEY_CURRENT_USER`
registry settings stay under the original user account. See
[Elevation](../guides/security-and-trust.md#elevation).

**Why:** Keeping the main process unelevated limits blast radius and prevents
home files, logs, or user registry values from being created under `root` or a
different Administrator account.

**Trade-offs and guardrails:** Declined elevation leaves privileged tasks and
their blocking dependents skipped (or failed under `--fail-on-skip` and CI)
while independent tasks still complete. Do not ask users to run `sudo dotfiles`
or elevate the entire CLI session, and keep elevated child scope as narrow as
possible.

## Codebase, tooling, and maintenance

### Lean Rust layout and minimal dependencies

**Decision:** Keep the Rust CLI modular but flat: avoid directories containing
only a single `.rs` file unless a platform or test split genuinely calls for
it, split oversized modules and test suites by responsibility into cohesive
sibling files, prefer small focused code over niche or lightly used crates in
[Cargo.toml](https://github.com/sneivandt/dotfiles/blob/main/cli/Cargo.toml),
and pick the smallest engine abstraction (`Resource`, `Operation`,
`Requirement`, or a plain function) that fits. See
[Extending the system](architecture.md#extending-the-system).

**Why:** Keeping the module tree and dependency graph lean reduces compile
times, dependency audit churn, and indirection in a personal CLI.

**Trade-offs and guardrails:** Do not introduce wrapper crates for small
self-contained helpers, do not create nested single-file folders, do not add
new engine traits for one-off domain logic, and keep sibling domains isolated
with cross-domain edges wired in
[catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs).

### Manual pinning for external tools and skills

**Decision:** External tool and skill versions outside Dependabot's ecosystems
stay manually maintained in place rather than managed by custom version
manifests or scheduled freshness bots:

- Remote APM skill references in
  [arch.yml](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/config/arch.yml)
  intentionally track floating branches (such as `#main`) instead of commit
  SHAs.
- Non-Dependabot CI tool pins (the APM version, Arch container digest, Qt
  version, `PSScriptAnalyzer`, inline Cargo tool versions such as `cargo-audit`,
  `cargo-deny`, `cargo-mutants`, and `cargo-nextest`, and standalone Linux
  installer scripts) live directly where used rather than in a centralized
  version manifest or automated staleness check.
- [lazy-lock.json](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lazy-lock.json)
  and the matching bootstrap commit in
  [lazy-bootstrap.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/vim/lua/lazy-bootstrap.lua)
  are updated manually rather than by scheduled freshness checks.
- By contrast, dotfiles-managed Arch package recipes under `packages/`
  intentionally check upstream release pins during `dotfiles update`
  (`recipe-versions`) because they maintain installed workstation packages
  rather than CI-only tooling.

**Why:** Dependabot already automates Cargo, npm, and GitHub Actions updates.
Building custom manifests, sync scripts, and staleness alerts for a handful of
low-churn tools adds maintenance surface and CI noise without matching value.

**Trade-offs and guardrails:** Manual pins can lag upstream until intentionally
bumped, and floating skill branches pick up upstream skill changes on install.
Do not propose central version-manifest files, automated staleness checks for
these tools, or commit-SHA pinning for floating APM skills unless a concrete
breakage or security incident justifies the extra machinery. Keep SHA-256
checksum verification on downloaded standalone installer archives and release
binaries.

### Isolated fixture testing, lightweight hooks, and change-aware CI

**Decision:** Verify changes against isolated temporary fixtures rather than
running `dotfiles update` or `dotfiles remove` against the live host. Keep
local [Git hooks](contributing.md#git-hooks) fast and scoped to the staged
index, and let [change-aware CI](ci-and-releases.md#change-aware-scheduling)
select heavy builds, browser suites, and container integration jobs behind an
aggregate `ci-success` gate.

**Why:** Isolated fixtures protect the development workstation from unintended
mutations, lightweight hooks discourage bypassing commits with `--no-verify`,
and change-aware CI keeps routine pushes quick without dropping required checks.

**Trade-offs and guardrails:** Never add tests that mutate the real home
directory, package database, or desktop session. Do not bloat
`hooks/pre-commit` with full builds, browser tests, or network calls. Do not
gate ordinary pushes on
[scheduled mutation testing](ci-and-releases.md#scheduled-mutation-testing),
and keep path filtering inside the CI classifier rather than workflow-level
filters that leave required checks stuck pending.

Continue to [Architecture](architecture.md) to see how the Rust CLI layers,
task graph, resources, and operations put these decisions into practice.
