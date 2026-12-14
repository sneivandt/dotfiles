---
title: Testing
description: Select and run existing checks for a patch, from focused commands through committed verification and native-platform coverage.
---

# Testing

Pick and run the smallest checks that cover what you changed, then verify the
committed patch using [Pre-push verification](pre-push-verification.md) before
pushing. To write a new regression or fixture, see
[Writing tests](writing-tests.md); to see what runs remotely after a push, read
[CI and releases](ci-and-releases.md).

Focused local checks can be your final local gate before pushing: there is no
mandatory full-suite run or second coordinator pass, and commit hooks stay
lightweight. Reuse passing results while their inputs, platform, command, and
toolchain are unchanged, and rerun when any of those change. A local pass never
proves a full host install, and a skipped check never counts as a pass.

Unless noted otherwise (or preceded by a `cd`), run every command below from
the repository root.

## Choosing coverage

| Change | Start with |
|---|---|
| Skills, agent instructions, or ordinary prose | Accuracy review plus affected metadata and source-link checks; skip Rust, site build, and browser runs |
| Docs routes, headings, rendering, navigation, search, or dependencies | Affected [site checks](#documentation-site); run build or browser tests only where they exercise the change |
| TOML, categories, or source layout | `config_drift` and local `config` stage |
| Task selection or dependencies | Affected command suite and `task_execution` |
| A concrete resource | Domain unit tests and affected lifecycle/end-to-end cases |
| Process execution | `cargo test --locked --profile ci infra::exec::` from `cli/` |
| Wrappers or hooks | [Wrapper and hook tests](#wrapper-and-hook-tests) |
| Desktop or application content | [Desktop shell](#desktop-shell) or [Application configuration](#application-configuration) |
| CI selection or workflows | Local `ci` stage and the changed job's command |
| Arch package recipes | Offline Linux recipe tests, config validation/drift, and PKGBUILD/install-script ShellCheck; verify upstream availability and native build/install in a disposable Arch home/cache |

Look at both the changed files and what tests actually read: a test can depend
on a shared helper, embedded asset, real config file, or snapshot even when its
own file was untouched (include deletions and both sides of renames). A
Markdown file embedded in the CLI is a CLI input, not ordinary prose. Broaden
your selection whenever impact is unclear or a focused check fails.

Rust edits usually need formatting, host Clippy, and the owning unit or
integration tests under the
[pinned toolchain](contributing.md#selecting-the-pinned-toolchain). Broaden to
the full Rust suite for shared config, catalog, scheduler, execution, or
lifecycle changes. Test-only edits generally need only the affected target;
Cargo or build edits need relevant compilation and dependency checks (add MSRV
checks when syntax, APIs, dependencies, or the MSRV itself could shift). Check
[Platform coverage parity](#platform-coverage-parity) to decide whether
Windows cross-target Clippy applies.

Before running checks, note briefly what changed, which checks you selected,
and what remains for CI.

### Isolation and side effects

| Kind of check | What it can change |
|---|---|
| Fixture tests | Temporary files, repositories, and subprocesses within controlled roots |
| Repository checks | Build caches and sometimes network access; CLI checks can write logs and selection metadata |
| Host integration | Real home files, packages, services, registry values, or Git history |

Never run live `update`, `remove`, package upgrades, elevation, or desktop
restarts to fill a test gap. Full install/remove and application integration
belong in disposable homes, runners, or VMs.

## Fast local sequence

### Targeted Rust tests

Use the [pinned toolchain](contributing.md#selecting-the-pinned-toolchain).
For example, to run every configuration drift test and just the `check`
command's integration tests, start at the repository root:

```sh
cd cli
cargo test --locked --profile ci --test config_drift
cargo test --locked --profile ci --test integration check_command::
```

Cargo applies a name filter to **every** selected test binary. Combining
the commands above would silently filter out the configuration drift tests.
To narrow down one failure, list the target's tests from `cli/`:

```sh
cargo test --locked --profile ci --test integration update_command -- --list
cargo test --locked --profile ci --test integration update_command::
```

Cargo filters match test-name substrings, and a typo can match zero tests
and still exit `0`. To require at least one passing test, run a focused
check from the repository root. It targets the library by default or a single
integration binary with `--test-target`:

```sh
python3 -B tests/check.py test --filter domains::files::resources::tests::symlink::
python3 -B tests/check.py test --test-target integration --filter check_command::
```

An ignored-only selection also fails. See the
[suite inventory](writing-tests.md#integration-test-suites) to locate a target,
or [Debugging](debugging.md) to trace a failure.

### Stage-based checks

The repository's unified cross-platform check and test runner is
[tests/check.py](https://github.com/sneivandt/dotfiles/blob/main/tests/check.py).
From the repository root, name one or more stages or choose a single group
(`--tests`, `--lint`, or `--all`). You can add `--strict` to either form.
The runner rejects extra selectors after a group or `--list` and fails if
the checkout lacks `.github/workflows/scripts/ci_metadata.py`.

```sh
python3 -B tests/check.py --list
python3 -B tests/check.py --strict fmt clippy test config
python3 -B tests/check.py --tests
python3 -B tests/check.py --lint
```

On Windows, use `python` instead of `python3`:

```powershell
python -B tests/check.py --list
python -B tests/check.py --strict fmt clippy test config
python -B tests/check.py --tests
```

Omitting stage names runs the default set (every core check, linter, and fast
host-safe isolated test suite for the current platform):

| Stage | What it checks |
|---|---|
| `fmt` | Rust formatting |
| `clippy` | Host Clippy across all targets with warnings denied |
| `test` | Full Rust test suite |
| `rustdoc` | Private-item docs and configured rustdoc lints |
| `config` | CLI configuration, source paths, and required config files |
| `docs` | Markdown links, skill metadata/fixtures, VitePress build, built links, and browser regressions (plus Rust doc contracts/selectors on Linux) |
| `ci` | Workflow contracts, path/release classification, linter discovery tests, aggregate gating, and actionlint (pure-Python contract/classification/gate tests plus native `actionlint` on Windows) |
| `shell` | Shared ShellCheck discovery and rules (default on Linux, opt-in on Windows) |
| `zsh` | Static Zsh syntax checks (`zsh -n`) across tracked Zsh files (Linux only) |
| `powershell` | PSScriptAnalyzer at Warning/Error severity |
| `python` | Ruff linting and formatting (`ruff format --check`) across repository Python scripts and tests |
| `lua` | Luacheck linting across Hyprland and Neovim Lua files (Linux only) |
| `qmllint` | Qt 6 `qmllint` across tracked Quickshell QML/JS files and QML test files (Linux only) |
| `structured` | Zero-dependency JSON/JSONC, TOML, YAML, and XML validation (`check-structured-files.py`) |
| `audit` / `deny` | Dependency advisories and dependency policy |
| `hook-inputs` / `hooks` | Staged-input guards, Git maintenance/template fixtures, and full commit-hook suite in a disposable repo (Linux only) |
| `wrapper` | Bootstrap wrapper parity (`test_parity.py`) plus isolated platform wrapper fixtures |
| `prompt` | PowerShell prompt fixtures |
| `desktop-hypr` / `desktop-python` | Hyprland helper script and Quickshell Python helper fixtures (Linux only) |
| `shell-config` / `vim-config` | Isolated Bash/Zsh and Vim/Neovim config fixtures (Linux only) |

Cargo stages use `--locked` and `--profile ci` where applicable, resolving
tools from `PATH` and failing on a mismatched Rust version rather than
switching toolchains automatically. Missing tools normally print `SKIP`;
passing `--strict` or `DOTFILES_CHECK_STRICT=1` turns both missing-tool
preflights and inner `unittest` skips (via `tests/runner.py`) into failures.
An installed tool's nonzero exit (including exit code `2`) fails its stage.
The runner continues with the remaining stages and reports all failures in
the summary. See [Analyzer prerequisites](#analyzer-prerequisites) for required tools.

Opt-in stages are `msrv` (checks compilation with the installed MSRV from
`cli/Cargo.toml` without downloading toolchains) and, on Linux, `qml` (Qt
`qmllint` and Qt Quick Test). `--tests` runs every host-safe test stage for the
current platform, `--lint` runs every static-analysis and formatting stage, and
`--all` runs default plus opt-in stages. None of them run mutation testing or
live host integration.

The Linux `docs` stage requires Python, Cargo, the Node version in
`docs/.node-version`, and the
[site dependencies and Chromium runtime](#documentation-site). Its Rust tests
check task selectors, TOML/JSON doc examples, JSON Lines output, and native
Unix transitions; its skill metadata validator checks frontmatter structure,
names, and descriptions using only the Python standard library.

The Markdown link checker scans tracked and unignored new Markdown files
(including unstaged moves), verifying relative links and resolving this
repository's GitHub `blob/main` and `tree/main` URLs, anchors, and line ranges
against the checkout (it does not fetch external URLs). For a quick link-only
run:

```sh
python3 -B .github/workflows/scripts/check-doc-links.py .
```

## Specialized checks

Pick only the recipes matching the files you edited. For committed-patch
verification, the pre-push coordinator, validation cache, and staged commit
hooks, see [Pre-push verification](pre-push-verification.md).

### Documentation site

See [docs/README.md](https://github.com/sneivandt/dotfiles/blob/main/docs/README.md#checks)
for local edit-loop checks, Playwright prerequisites, and live preview
commands, and [Pre-push verification](pre-push-verification.md) for
committed-patch checks.

### CLI validation

Run the `config` stage's checks directly against your checkout without wrapper
bootstrap:

```sh
cd cli
cargo run --locked --profile ci -- check --root .. --profile desktop \
  --only diagnostics,symlink-sources,config-files
```

This fails on configuration diagnostics, checks symlink and permission sources
(including inactive categories), and verifies required TOML files; structural
conflicts abort earlier during loading.

Include local APM package validation with:

```sh
cd cli
cargo run --locked --profile ci -- check --root .. --profile desktop --verbose
```

Pass `--overlay /path/to/private-dotfiles` to validate an overlay alongside the
main repo (keeping its output private until sanitized). Script and config
linters (ShellCheck, PSScriptAnalyzer, Ruff, Luacheck, Qt 6 `qmllint`, and
structured-file checks) run through `tests/check.py --lint`, the pre-commit
hook, and CI rather than `dotfiles check`.

To reproduce Linux CI's APM deployment check with APM 0.37.0 on `PATH`:

```sh
cargo build --locked --profile ci --manifest-path cli/Cargo.toml
python3 -B tests/integration/test_apm.py cli/target/ci/dotfiles
```

This copies the public base packages into a temporary home and checkout; its
final frozen install must reject a deliberately edited file rather than
overwriting it.

### Analyzer prerequisites

| Check | Required tools |
|---|---|
| Local APM package validation (`dotfiles check`) | `apm` |
| ShellCheck (`shell` stage) | `shellcheck` and POSIX `sh` |
| PSScriptAnalyzer (`powershell` stage) | PowerShell 7 (`pwsh`) and the PSScriptAnalyzer module |
| Python (`python` stage) | `ruff` |
| Lua (`lua` stage) | `luacheck` |
| QML lint (`qmllint` stage) | Qt 6 `qmllint` (Qt 6.9+ enables strict explicit-category mode) |
| QML tests (`qml` stage) | Qt 6 `qmltestrunner` and `qmllint` |

Missing `apm` causes the CLI's APM check to skip (turning into a failure under
`--fail-on-skip` or `CI`). Script linting for PowerShell requires
PowerShell 7 (pwsh) and the PSScriptAnalyzer module; Windows PowerShell cannot
substitute for it.

If `pwsh` is installed but the PSScriptAnalyzer module is missing or broken,
`tests/check.py` (with `--strict`, or on Linux) and the pre-commit hook fail
(on Windows, `tests/check.py` skips `powershell` if PSScriptAnalyzer is missing
unless `--strict` is passed).

### Wrapper and hook tests

These isolated fixtures stub out external tools instead of downloading or
installing the real CLI (for full commit-hook integration, see
[Full commit-hook suite](pre-push-verification.md#full-commit-hook-suite)):

```sh
python3 -B tests/hooks/test_hook_inputs.py \
  test_staged_ci_guards test_staged_ci_guard_deletions
python3 -B tests/wrapper/test_shell_wrapper_linux.py --isolated \
  test_wrapper_preserves_runtime_context test_wrapper_uses_cargo_artifact
```

Omitting test names runs every case in `test_hook_inputs.py` (its build
metadata case needs the pinned Rust toolchain and skips otherwise).

On Windows, dot-source the wrapper suite to invoke individual isolated cases:

```powershell
. .\tests\wrapper\Test-ShellWrapper.ps1
Test-IsolatedWrapperPath
Test-CargoArtifactPath
```

Full wrapper suites can build or copy binaries or read `BINARY_PATH`, so read
their setup before running every case.

### Cleanup retention and Git templates

```sh
python3 -B tests/hooks/test_maintenance.py
```

Verifies branch cleanup, protected branches, worktrees, and retention rules in
temporary repos and directories without starting services or touching real user
files.

### Desktop shell

QML checks require Qt 6 (`qmllint` and `qmltestrunner`; Qt 6.9+ runs strict
explicit-category `qmllint` rules) and replace Quickshell components with test
doubles so your live desktop stays untouched:

```sh
python3 -B tests/check.py --strict qmllint
python3 -B tests/check.py --strict qml
```

Run the Python helper, stock-cache, and lock-script suites in isolation:

```sh
python3 -B tests/runner.py tests/desktop/quickshell/python
python3 -B tests/runner.py tests/desktop/hypr
```

Pass `--strict` (or set `DOTFILES_CHECK_STRICT=1`) to fail if any `unittest`
case skips. Offscreen suites verify logic and layout rather than live
rendering, focus, or networking.

CI also runs `qmllint` against the real installed Quickshell QML modules and
launches the real Quickshell config under headless software-rendered Sway in a
disposable Arch container to verify bar space reservation, workspace
switching, output hotplug/resize/disable, and Swaylock session locking.
Passing `--native-hyprland` requires a disposable GPU-capable runner for nested
Hyprland and Hyprlock (failing loudly if unavailable). Neither container mode
tests passwords, systemd user services, physical monitors, or suspend/resume.

### Application configuration

Run the isolated shell, Vim/Neovim, and PowerShell prompt fixtures:

```sh
python3 -B tests/shell/test_shell_config.py
python3 -B tests/vim/test_vim_config.py
pwsh -NoProfile -File tests/shell/Test-Prompt.ps1
```

Use `test_vim_config.py` for [Neovim bootstrap changes](../guides/application-settings.md#first-launch-and-plugins).
It checks the pinned revision with a fake Git executable in an isolated data
directory. Starting Neovim in your own home can install missing plugins.

Installed-home application smoke harnesses live under `tests/integration/`
(`test_git.py`, `test_bash.py`, `test_zsh.py`, `test_vim.py`, `test_nvim.py`);
each runs every check by default or accepts specific test names (and `--strict`
to fail on skips).

The PowerShell suite checks first-start discovery, custom Cargo paths, literal
fragment directories, and `PATH` deduplication on reload. Install required
tools so cases actually run rather than skipping.

### CI selection fixtures

```sh
python3 -B .github/workflows/scripts/test_ci_changes.py
```

Tests path classification, aggregate `ci-success` gating, release contracts,
renames and deletions, unusual paths, and invalid ranges using temporary repos
and mocked `gh` calls (pass `ClassificationTests GateTests` to run just those
groups). Run the local `ci` stage too whenever workflow YAML or contracts
change. See [CI and releases](ci-and-releases.md) for how gating and
[release selection](ci-and-releases.md#release-selection) work remotely.

## Focused mutation testing

Mutation testing temporarily introduces small code faults to test whether your
assertions catch a flipped branch, dropped error, or broken preview. Use it
selectively before pushing when ordinary assertions still leave a real gap:

| Change or uncertainty | Local mutation choice before pushing |
|---|---|
| Data preservation, permissions/elevation, dry-run safety, or failure/partial-success propagation | Run focused mutations when a guard or preserved-state assertion could pass despite broken behavior |
| Safety tests are weakened, consolidated, or substantially rewritten | Recheck the affected production function/module, even when only tests changed |
| A known surviving mutant is being fixed | Replay that mutant or its original source range and verify it is caught |
| Prose/configuration, mechanical refactoring, or low-risk behavior already directly asserted | Ordinary focused checks are usually sufficient; do not add mutations automatically |

Mention your mutation choice briefly alongside your selected checks. Target
only the relevant file or function on its native platform rather than the whole
crate, and do not defer a known safety-test gap to a later on-demand run (for
native Windows paths unavailable locally, report the gap or trigger a focused
manual remote run).

Follow [Mutation testing](mutation-testing.md) to keep the original source
range, inspect survivors, and clean up generated mutation artifacts (a
zero-mutant run proves nothing).

## Platform coverage parity

When running Linux checks from Windows, keep your checkout on WSL's native
Linux filesystem (such as `~/src/dotfiles`) rather than under `/mnt/c`. Several
fixtures create temporary directories **inside the checkout** requiring Unix
permission bits and non-UTF-8 filenames that Windows mounts cannot represent
(changing `TMPDIR` alone will not relocate them).

Linux cross-target Clippy catches Windows `cfg`-gate, type, and import mistakes
without needing a second OS locally:

```sh
cd cli
cargo clippy --locked --profile ci --target x86_64-pc-windows-gnu \
  --all-targets -- -D warnings
```

It does **not** exercise Windows registry, UAC, symlink/junction, path, or
process execution; native Windows tests (locally or in exact-commit CI) must
cover those. See [Platform coverage](ci-and-releases.md#platform-coverage) for
the full matrix.

Executor tests spawn their ignored child-process fixture internally, so do not
invoke it directly with `--ignored`.

Next, see [Writing tests](writing-tests.md) when adding new regressions, or
[Pre-push verification](pre-push-verification.md) before pushing a commit.
