---
title: CI and releases
description: Understand change-aware CI, required checks, platform coverage, documentation publishing, and binary release selection.
---

# CI and releases

After a push to `main` passes CI, two workflows independently decide what to
publish. Pages deploys the tested site if CI built it and the commit is still
current. The release workflow checks for binary or publishing changes since
the last release. A docs-only push can therefore finish a previously missed
release without the documentation itself triggering a new version.

## Reading a run

1. Find the [CI run](https://github.com/sneivandt/dotfiles/actions/workflows/ci.yml)
   for the exact pushed SHA. Confirm the event and branch, not just the commit title.
2. Check **All CI Checks Passed** (job ID `ci-success`). If it fails, read
   the **CI: Classify changes** log for classification errors and the list
   of selected checks, then open the failed job or use the
   [path classifier](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/scripts/classify-ci-changes.py)
   to investigate an unexpected skip.
3. For a successful push to `main`, check [documentation publishing](#documentation-publishing)
   and [release selection](#release-selection) separately. A green CI run
   doesn't tell you whether either artifact went live.

[ci.yml](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/ci.yml)
triggers on pushes to `main`, pull requests targeting `main`, and manual
dispatch, with no workflow-level path filters that could leave required checks
stuck pending.

```mermaid
flowchart TB
    accTitle: CI gates documentation and binary publication separately
    accDescr: Changed paths select CI jobs. After successful same-repository push CI on main, Pages deploys a built site only while its commit is current. Release selection separately checks for pending binary or publishing changes.
    Gate["Main push passes CI"] --> Pages(("Pages"))
    Gate --> Release(("Release"))
    Pages --> Site(("Deploy<br/>site"))
    Release --> Binary(("Publish<br/>CLI"))
```

Each workflow can publish or skip independently. Only successful
**push** runs on `main` in this repository can publish. Pull request and
manual CI runs never publish either output.

Every run selects Markdown links, link and metadata fixtures, skill metadata,
workflow syntax with actionlint and ShellCheck, workflow contracts, and
classifier tests. The sensitive-data scan needs a commit range; manual
dispatch doesn't supply one. Site builds, browser suites, Rust builds, and
integration jobs are conditional. The `ci-success` gate always runs at the
end and verifies that every selected
gating job succeeded and every unselected job was skipped, failing on missing
outputs, cancellations, unexpected skips, or classifier errors.

Classifier tests run with link and skill checks so selected jobs can start
without waiting for the tests. Windows Clippy runs in parallel with the Windows
build so integration jobs can use the binary as soon as the build passes.
Both checks still gate publication.

Coverage jobs are informational and don't gate publication. Mutation testing
runs in a separate workflow. Share the SHA and run URL together so readers
can distinguish the result from a later push.

## Change-aware scheduling

The classifier chooses jobs by changed input, platform, linter, and
application. A push diffs against the previous tip only when that tip's push CI
succeeded. Otherwise CI selects full coverage and compares from a successful
ancestor, or from the empty tree if it finds none, so pending changes aren't
lost from the range. If GitHub can't return the list of successful runs for
that fallback, classification fails instead of guessing.

| Changed input | Typical additional coverage |
|---|---|
| `docs/`, Pages workflow, or site tooling | Site build, npm audit, and browser regressions; published guides also select Rust documentation contracts |
| Skills, Markdown outside the site, known editor/repository metadata | Always-on checks only |
| Rust source, embedded assets, Cargo/build/toolchain configuration | Both platform builds, Rust checks, documentation contracts, profiles, round-trips, wrappers, and applications |
| Standalone Rust integration tests/fixtures | Both platform builds and Rust checks, not unrelated application/wrapper jobs |
| Cargo manifests/lockfiles | Dependency audit and deny in addition to Rust checks |
| `cli/deny.toml` or formatting policy | Dependency-policy or formatting check respectively |
| `conf/` | Validation, drift, and profile/round-trip checks; `system-files.toml` and `chmod.toml` also select Rust checks, `systemd-units.toml` selects lock-script checks, and package/Git/symlink manifests select applications |
| `system/` | Linux Rust checks, configuration validation/drift, and profile/round-trip checks |
| `packages/` recipes | Linux build/Rust checks, config validation/drift, ShellCheck, and Arch container recipe acceptance (plus APM checks for `packages/apm/`) |
| Managed application files | Configuration checks and the affected application/script fixtures; Rust-tested files (Git templates, the VS Code wrapper, and the first-login systemd unit) also select Rust checks |
| Quickshell | Linux Python fixtures, `qmllint` (against mocks and real installed Quickshell), and offscreen QML/session checks |
| Wrappers | The affected platform's build and wrapper integration |
| Hooks | Hook and staged-input fixtures; hook-only edits do not request CLI builds. Changes to `check_lint.py` also select staged-input fixtures. |
| Shell, Zsh, PowerShell, Python, Lua, or structured (`*.json`, `*.toml`, `*.yml`, `*.yaml`, `*.xml`, `fonts.conf`, `nuget.config`) files | The matching linter (`ShellCheck`, `Zsh syntax`, `PSScriptAnalyzer`, `Ruff`, `Luacheck`, or `Structured files`) in addition to other selected work |
| CI workflow/shared orchestration, manual dispatch, or unknown inputs | Conservative full CI |
| Release workflow/selection | Publication eligibility without unrelated CI compilation |

Deletions and both sides of renames count. An invalid range passed to the
classifier fails. With a valid empty diff, no path-based jobs are selected
unless full CI was requested or the Pages baseline calls for a site build.

Cargo jobs run with `--locked --profile ci`, and downstream integration jobs
reuse the uploaded binaries from that run rather than downloading an older
release. Config-only Linux runs execute `config_drift` instead of the entire
Rust test suite unless full Rust coverage was also selected.
The full Linux Rust suite includes the documentation contracts. Only changes
to published guides or the docs runner without full Rust coverage need the
separate contract job.

## Platform coverage

Each row runs only when the classifier selects that job:

| Check | Linux | Windows |
|---|---|---|
| Rust build, Clippy, tests | Native | Native |
| Profile previews and config checks | Both profiles | Both profiles |
| Public APM packages | Pack checks, local skill redeployment, frozen install, and audit in a disposable home | Pack checks, local skill redeployment, frozen install, and audit in a disposable home |
| Update/remove round-trip | Yes | Yes |
| Wrappers | POSIX | PowerShell |
| Application integration | Git, Bash, Zsh, Vim, Neovim | Git |
| PowerShell prompt fixtures | Yes | Yes |
| Desktop helper script fixtures | Hyprland and Quickshell Python suites | No (Linux-only desktop scripts) |
| Quickshell | Offscreen QML lint/tests, real-Quickshell `qmllint`, and startup under headless Sway | No |
| Arch package, system-file, and offline systemd acceptance | Disposable Arch container | No |
| Full commit-hook suite | Yes | No |
| Coverage reports | Yes | Yes |

Read the results with these limits in mind:

- The Arch container covers package installs, a system file merge, denied
  elevation, offline user unit drop-ins, redirected directories, and repeat
  runs. Offline recipe checks validate release descriptors and PKGBUILDs,
  run namcap, and build packages from synthetic archives.
- Quickshell starts under headless Sway, not Hyprland.
- Profile previews skip VS Code. Profile checks omit external APM validation.
- Windows has no full Git hook suite. The application integration job skips
  packages, VS Code, and APM. A separate Windows job covers APM.

## On-demand mutation testing

[mutation.yml](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/mutation.yml)
runs only when started manually. It doesn't gate push CI, releases, or Pages.

Leave `mutation_base` blank on main to compare against the last successful
default or legacy scheduled run on that branch. Failed and cancelled runs
don't advance the baseline. With no verified baseline the workflow scans
all source. An API or history error stops the workflow.

On Linux, changed Rust files are mutated in full (including production code
beside inline tests), and module-local tests or tracked inputs read by Rust
tests (`conf/*.toml`, Arch recipe descriptors, `system/` fragments, managed
systemd units, Git templates, and contract-tested docs) recheck their owning
modules. Changes to `cli/tests/`, shared test helpers, embedded assets,
Cargo/build/toolchain files, or mutation scripts recheck all source. Unless
changes are strictly Linux-only, the fixed two-shard Windows suite also runs
for registry, PATH encoding, elevation, file placement, and locks; unrelated
docs and config changes skip both suites.

When there are Linux inputs, planning checks each focused filter against
`cargo mutants --list` for its entire source file. A stale filter stops the
plan and names the affected suite. Only mutants in the selected diff count
toward the shards.

To replay a range, enter an ancestor SHA in `mutation_base`. Replays don't
advance the baseline. The job summary lists tested ranges, counts, missing
reports, and commands to repeat the run. Reports remain available for seven days.

Linux splits the work into library, CLI and integration, and focused shards.
They use the mutants profile and cargo-nextest with fail-fast enabled.
Survivors, timeouts, tool errors, and incomplete coverage fail the workflow.

Because passing push CI does not run mutations, dispatch the workflow
periodically or after larger Rust changes when you want remote Linux and native
Windows verification. For local runs before pushing, see
[Focused mutation testing](testing.md#focused-mutation-testing).

## Scheduled dependency checks

[dependency-security.yml](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/dependency-security.yml)
runs `cargo audit`, `cargo deny check all`, and a lockfile-only docs `npm audit`
weekly and on manual dispatch. The Rust policy check still runs if the advisory
check finds a problem. The scheduled workflow doesn't build the site; the
separate CI site job audits after installing dependencies and before building.
npm advisories at any severity fail the audit.

This workflow doesn't gate `ci-success` or trigger releases. Enable Actions
failure notifications and Dependabot alerts separately, and watch that GitHub
hasn't disabled the schedule on an inactive repo.

## Documentation publishing

On a push, CI compares site inputs with the last successful Pages deployment
as well as the CI comparison base. A later push, even one that only changes
code, can rebuild unpublished site changes. If CI can't verify a Pages baseline,
it selects a site build.

After passing push CI on `main`, **Publish documentation** uses that exact run's
`docs-site` artifact. If **Docs: Content and site** was skipped, there is
nothing to deploy. If the build is superseded on `main`, follow the current
commit's CI instead of retrying the older deployment. For a failed deployment
of the current commit, see the retry steps in
[Configure publishing](https://github.com/sneivandt/dotfiles/blob/main/docs/README.md#configure-publishing)
in the site maintenance guide.

## Release selection

[release.yml](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/release.yml)
triggers after passing same-repository push CI on `main`. Its read-only
selection job compares the net changes at that exact tested SHA against the
latest published, non-draft, non-prerelease GitHub release. Binary changes
reverted before publication don't count.

The [release policy](https://github.com/sneivandt/dotfiles/blob/main/.github/workflows/scripts/release_inputs.py)
selects publication for binary and publishing-pipeline changes, including
edits to the policy itself. The first release always runs. Any edit under
`cli/src/` (including inline tests and embedded assets) or an unknown
top-level input conservatively selects publication.

Changes to CI scheduling rules in `classify-ci-changes.py` or `ci_metadata.py`
still run full CI. On their own they leave the published binaries in place,
as do docs, ordinary config, wrappers, standalone tests, and lint configs.

Commits at or behind the published tag skip. API errors, missing tags, or
diverged release history fail selection; check the **Check CI succeeded**
job in the **Release** workflow rather than treating a skipped build as
an intentional no-release decision.

When selected, the workflow:

1. Resolves the version and commit SHA once for every build job.
2. Builds Linux x86-64/AArch64 and Windows x86-64 binaries without dependency
   caches.
3. Generates SHA-256 checksums and build provenance attestations with scoped
   publishing permissions.
4. Verifies every attestation is retrievable before publishing the release.

Release runs serialize without cancelling an active publisher. Tags follow
`vYYYY.MM.DD-N` (UTC date plus daily sequence number), independent of the crate
version in `Cargo.toml`.

Always verify the published tag, commit, and assets before reporting a release
as live. For client-side verification, see
[Release downloads](../guides/security-and-trust.md#release-downloads).

## Changing automation

Keep job conditions, classifier outputs, and `ci-success` dependencies in sync,
and mark every new job clearly as gating or informational. Keep workflow
permissions narrow, pin external Actions to full commit SHAs, and reuse shared
helpers in
[workflow scripts](https://github.com/sneivandt/dotfiles/tree/main/.github/workflows/scripts/).

Validate changes with the local `ci` stage, the affected job's command, and
[CI selection fixtures](testing.md#ci-selection-fixtures) (covering affected
and unaffected paths, renames, deletions, and unexpected skips).
