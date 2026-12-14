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

### Fixed profiles, additive categories, and local Git state

**Decision:** Profiles (`base` and `desktop`) and platform categories (`linux`,
`arch`, `wsl`, and `windows`) are a fixed set defined in Rust rather than
user-defined in TOML. Matching category sections combine additively (hyphens
act as AND, and all matching sections contribute rather than more specific
headers overriding broader ones), while per-machine selections
(`dotfiles.profile` and `dotfiles.overlay`) live in repository-local Git config
instead of a separate state file under `~/.config`. See
[Profiles and categories](../guides/profiles-and-categories.md).

**Why:** A closed vocabulary catches typos immediately and prevents per-host
profile sprawl, additive sections keep shared defaults readable without
duplication, and storing two selections in `git config --local` ties host state
to the checkout without adding another state file format to manage.

**Trade-offs and guardrails:** Machine-specific differences belong in a
[private overlay](../guides/private-overlays.md), and linked Git worktrees
share repository-local Git config (pass `--profile` when a worktree needs a
different profile). Do not add custom profile names or arbitrary hostname tags
in TOML, do not switch category headers to specificity-based override rules,
and do not introduce a `~/.config/dotfiles` state database.

### Three-layer separation for AI agent configuration

**Decision:** Coding-agent configuration is split into three independent
layers: harness preferences edited key-by-key in
[agent-settings.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/agent-settings.toml),
reusable cross-project skills and MCP servers deployed through Microsoft APM
fragments under
[symlinks/apm/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/),
and repository-local instructions kept inside each checkout (`AGENTS.md` and
`.agents/skills/`). APM fragments declare explicit `targets` instead of relying
on APM auto-detection, merge in filename order rather than TOML overlay
precedence, and keep host-detected integrations (Copilot App workflows and
Copilot Cowork skills) separate from manifest targets. See
[Agent configuration](../guides/agent-configuration.md).

**Why:** Adjusting a model or UI preference should not require redeploying
plugins, repository-specific guidance should never leak into the home
directory, and explicit targets stop APM from deploying into unmanaged harness
directories it happens to detect.

**Trade-offs and guardrails:** Contributors must place each customization in
the owning layer and preserve explicit `targets` in the base fragment. Do not
collapse harness preferences into APM packages, remove explicit `targets` to
rely on APM auto-detection, or conflate filename-ordered APM fragment merging
with TOML overlay replacement.

### Systemd and UWSM own the Arch desktop lifecycle

**Decision:** On Arch Linux desktop machines, UWSM starts Hyprland from `tty1`,
exports shared session environment variables, and activates
`graphical-session.target` so long-running desktop daemons (Quickshell,
Hypridle, Hyprpaper, Mako, Gammastep, keyring, and polkit agent) run as systemd
user units rather than Hyprland `exec-once` lines. Hyprland is configured in
Lua ([hyprland.lua](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/hypr/hyprland.lua)
and `conf/*.lua`) rather than native `.conf` syntax, Quickshell shares state
modules across bars and popups, and `dhcpcd.service` is left untouched so a
failed NetworkManager startup cannot cut off networking. See
[Arch desktop](../guides/arch-desktop.md).

**Why:** User services provide consistent restart, logging, and teardown
semantics without duplicating daemon lists in the compositor, Lua keeps modular
Hyprland settings structured and lintable, and leaving `dhcpcd.service` alone
avoids severing network access on freshly provisioned or remote hosts.

**Trade-offs and guardrails:** Adding a background desktop daemon means
declaring a user unit bound to `graphical-session.target` and enabling it in
[systemd-units.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/systemd-units.toml)
instead of adding a compositor `exec-once` line. Do not mix plain
`hyprland.conf` snippets into the Lua tree, duplicate daemon startups in
Hyprland, or automatically disable `dhcpcd.service`.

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
pull live config changes (and upgrade Arch packages incidentally when
installing a missing package; see
[Ensure declared packages are present, leave routine upgrades manual](#ensure-declared-packages-are-present-leave-routine-upgrades-manual)).
Do not split `update` into mandatory separate sync and apply commands, hide
standard profile tasks behind extra opt-in flags, or remove the mid-run reload
boundary that prevents applying stale configuration.

### Ensure declared packages are present, leave routine upgrades manual

**Decision:** `packages` and `aur` converge package presence, not latest
versions. On Arch Linux, `pacman -Syu --needed --noconfirm` runs only when at
least one declared native package is missing (avoiding partial upgrades).
Otherwise the task checks inventory without installing or upgrading anything.
On Windows, WinGet installs with
`--exact --no-upgrade` and never runs `winget upgrade --all`. Routine system
upgrades stay manual (`paru -Syu` on Arch after `dotfiles update` refreshes
custom recipe pins, or `winget upgrade` on Windows), and broken or unavailable
custom recipes under `packages/` fail rather than falling back to the public
AUR. See [Package management](../guides/package-management.md).

**Why:** Separating configuration convergence from full system upgrades keeps
routine `dotfiles update` runs predictable while still honoring Arch's rule
against installing new packages against an unupgraded database.

**Trade-offs and guardrails:** Installing a newly declared Arch package can
still upgrade installed packages during that transaction, and keeping software
current requires deliberate upgrade commands. Do not switch Arch installs to
`pacman -S`, do not add unconditional `pacman -Syu` or `winget upgrade --all`
to `dotfiles update`, and do not fall back to public AUR packages when a
dotfiles-managed recipe fails.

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

### Ordering-only cross-domain edges and no transactional rollback

**Decision:** Cross-domain dependencies in
[catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs)
default to ordering-only waits (`after`) rather than blocking dependencies
(`requires`) unless the downstream task genuinely cannot act without the
predecessor's output (such as `apm` requiring `symlinks`). Failed or
interrupted runs keep completed changes in place rather than attempting
rollback. See
[Dependencies and assessment](architecture.md#dependencies-and-assessment) and
[Error handling and observability](architecture.md#error-handling-and-observability).

**Why:** An unrelated failure in one domain (for example, one unavailable
package) should not stop tasks such as `systemd`, `login-shell`, or
`system-files` from inspecting their actual prerequisites and converging what
they can. External package managers, services, and system-file merges cannot be
rolled back reliably anyway, and idempotent reruns recover cleanly once the
underlying error is fixed.

**Trade-offs and guardrails:** Downstream tasks must check their own runtime
prerequisites through [Requirements](architecture.md#requirements) rather than
assuming an ordering predecessor succeeded, and callers must fix failures and
rerun instead of expecting automatic undo. Do not turn cross-domain ordering
waits into blocking dependencies by default, and do not build synthetic
rollback pipelines over external commands.

## Safety and system boundaries

### Fail-closed inspection and preserving unmanaged files

**Decision:** Discovery failures and unreadable targets are reported as
`Unknown`, never treated as `Missing`. Removal refuses to act when ownership is
uncertain, and structural configuration loading rejects unknown TOML keys and
invalid declarations across inactive categories too (while conflict merging
runs on active sections, with inactive Windows registry declarations retained
for `check` diagnostics on non-Windows hosts). Existing files follow three
explicit ownership tiers:

- **Whole-file targets:** `symlinks` reports existing files, directories, and
  unrelated links as conflicts. `create-only` system files accept identical
  content but never overwrite different content.
- **Key- and rule-level targets** (`system-files` using `toml`, `json`, `ini`,
  or `pam`, `agent-settings`, `git`, and `registry`): declared keys or
  rules merge into existing files while preserving unrelated settings, failing
  closed on malformed files, duplicate JSON keys, or unsafe paths.
- **Generated tool outputs** (`~/.apm/apm.yml`, `paru.conf` when custom Arch
  recipes are prepared, and managed Copilot App workflow state): replaced or
  reconciled as documented tool outputs rather than merged line by line.

**Why:** A transient probe error, permission issue, or unexpected local file
must never trigger speculative creation, silent clobbering, or deletion of user
data, while structured partial ownership lets dotfiles manage specific keys in
shared system or harness files without taking over the whole file. Strict
schema validation catches typos before they fail on another machine.

**Trade-offs and guardrails:** Whole-file conflicts require manual inspection
and backup before retrying, and broken config in an inactive platform section
blocks loading until fixed (with `dotfiles update --only repo` preserved as the
recovery path). Do not add `--force` overwrite flags that clobber conflicting
user files, do not treat failed probes as absence, do not silently ignore
unknown TOML keys or substitute defaults for invalid input, and do not expand
whole-file replacement beyond explicitly documented generated outputs.

### Fail-closed release verification and embedded publisher

**Decision:** Both bootstrap wrappers and CLI self-update verify downloaded
release binaries with SHA-256 checksums, GitHub build provenance
(`gh attestation verify`), and a `--version` smoke check before accepting or
replacing a binary. GitHub CLI (`gh`) is a hard requirement with no silent
fallback when `gh` is missing or unauthenticated. Self-update pins its
publisher inside the compiled binary (ignoring later changes to Git `origin`),
and automated `gh` calls disable interactive prompts and desktop keyrings. See
[Release downloads](../guides/security-and-trust.md#release-downloads).

**Why:** Verifying both bytes and build origin stops tampered downloads or
redirected remotes from executing untrusted binaries, and disabling interactive
prompts and desktop keyrings keeps unattended runs deterministic.

**Trade-offs and guardrails:** Bootstrapping a release binary requires `gh`
(or `--build` from a reviewed checkout), and machines whose `gh` credentials
live only in a desktop keyring need `GH_TOKEN` or `GITHUB_TOKEN`. Do not make
provenance verification optional when `gh` is absent, do not fall back to
checksum-only downloads, and do not let `origin` or `DOTFILES_RELEASE_REPO`
retarget an existing release binary's self-update publisher. Keep
`DOTFILES_SKIP_ATTESTATION=1` and `--skip-attestation` strictly opt-in and
never bypassing SHA-256 checks.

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
bumped, and floating skill branches pick up upstream skill changes on install
(a deliberate trust-posture contrast with SHA-pinned GitHub Actions and
attested release binaries, accepted for low-churn personal use). Do not propose
central version-manifest files, automated staleness checks for these tools, or
commit-SHA pinning for floating APM skills unless a concrete breakage or
security incident justifies the extra machinery. Keep SHA-256 checksum
verification on downloaded standalone installer archives and release binaries.

### Decoupled docs publishing, binary releases, and date-based tags

**Decision:** Documentation publishing
([pages.yml](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/pages.yml))
and CLI binary releases
([release.yml](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/release.yml))
run independently after passing same-repository push CI on `main`. Binary
releases use date-based tags (`vYYYY.MM.DD-N`) decoupled from the crate version
in [Cargo.toml](https://github.com/sneivandt/dotfiles/blob/main/cli/Cargo.toml),
and release selection compares the tested commit against the last published
release rather than the previous push. See
[CI and releases](ci-and-releases.md).

**Why:** Docs-only pushes update the website without churning binary releases,
date-based tags avoid manual SemVer ceremony for a personal CLI, and comparing
against the last published release lets a later push automatically recover an
earlier failed publish.

**Trade-offs and guardrails:** `Cargo.toml` does not track published release
tags, and a docs-only push can still finish an earlier unpublished binary
release. Do not couple Pages deployments to binary releases, do not add SemVer
bump automation or `Cargo.toml` version-sync commits, and do not change release
selection to diff only against the prior commit.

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
[on-demand mutation testing](ci-and-releases.md#on-demand-mutation-testing),
and keep path filtering inside the CI classifier rather than workflow-level
filters that leave required checks stuck pending.

Continue to [Architecture](architecture.md) to see how the Rust CLI layers,
task graph, resources, and operations put these decisions into practice.
