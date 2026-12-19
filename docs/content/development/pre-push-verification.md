---
title: Pre-push verification
description: Verify committed patches before pushing with the cross-platform pre-push coordinator, validation cache, staged commit hooks, and sensitive-pattern scanner.
---

# Pre-push verification

Refresh the destination branch and review every outgoing commit. If the
previous push failed CI, compare against the last successful ancestor so
you include the changes that still need verification. Run checks against
the committed files, not a working tree with uncommitted fixes.

If [focused checks](testing.md#choosing-coverage) already cover that exact
patch, reuse them. Otherwise choose [documentation checks](#documentation-and-skills)
or the [implementation and mixed patch workflow](#implementation-and-mixed-patches).
[Staged hook checks](#staged-hook-checks) cover the index, not the outgoing
commit range.

## Committed verification

### Documentation and skills

Pick the affected checks from the
[site maintenance README](https://github.com/sneivandt/dotfiles/blob/main/docs/README.md#checks).
For broad site changes or uncertain impact, `python docs/check.py --committed`
runs the full site suite once on a native platform.

### Implementation and mixed patches

The optional pre-push coordinator applies CI's path classifier locally. It
checks links and skill metadata without npm. Only site inputs or full checks
select npm setup, the site build, and browser tests. Inspect `--plan` first
and prefer focused commands from [Testing](testing.md) when your coverage is
already clear. With Python 3.11+, run from the repository root:

<PlatformCommands>
<template #linux>

```sh
python3 -B .github/workflows/scripts/pre-push.py --plan
python3 -B .github/workflows/scripts/pre-push.py
```

</template>
<template #windows>

```powershell
python .github\workflows\scripts\pre-push.py --plan
python .github\workflows\scripts\pre-push.py
```

</template>
</PlatformCommands>

This cross-platform entrypoint supports both OSes. On Windows it runs docs
plus selected native Rust, config, PowerShell wrapper, and prompt fixtures in
a temporary native checkout, then delegates the Linux worker to your default
WSL distro (storing Linux snapshots in `/tmp` and WSL Cargo artifacts in a
separate Linux cache so fixtures run on a real Linux filesystem).

The Windows coordinator runs the selected link and site checks once and
forwards that exact commit's pass to WSL. It avoids duplicate PSScriptAnalyzer
and Windows cross-target Clippy runs while still running both Linux and Windows
Rust tests. A Linux-only run keeps Windows cross-target Clippy and notes the
native Windows gap.

If you already passed `docs/check.py` for this exact commit, set `docs_sha`
to the SHA it printed and pass `--docs-checked "$docs_sha"` to skip link and site
checks. The Linux worker still runs selected Rust documentation contracts,
either separately or as part of the full Rust suite.

### Validation cache

The coordinator stores a per-checkout, per-platform Cargo cache under
`~/.cache/dotfiles-pre-push/`. Inspect its path, size, and free disk space
without changing anything:

<PlatformCommands>
<template #linux>

```sh
python3 -B .github/workflows/scripts/pre-push.py --cache-status
```

</template>
<template #windows>

```powershell
python .github\workflows\scripts\pre-push.py --cache-status
```

</template>
</PlatformCommands>

To inspect the Linux cache from Windows, run the Linux command in WSL. Before
compiling Rust, the coordinator locks its cache and clears its own build output
if free space is under 10 GiB (stopping if free space stays below 10 GiB).
Ordinary Cargo commands still use the checkout's own build directory.

### Baseline and prerequisites

Refresh `origin/main` before planning. By default, the checker uses
GitHub CLI to verify the push CI result for that commit. If it did not succeed,
the checker selects full coverage from a successful ancestor so pending source
changes stay in scope even when the latest fix only edits tests. API errors,
missing auth, or a missing successful ancestor fail loudly rather than silently
narrowing coverage.

For offline work, another destination, or a retry, set `base_sha` to the
original verified SHA and pass `--base "$base_sha"`. Keep that same baseline
throughout recovery. Don't replace it with the failed commit. You can also
specify the target commit with `--head "$head_sha"`.

Use `--plan` to see the selection without running checks. Use `--full` when
you need every check.

The checker exports the target commit into temporary Git checkouts and runs
CI-selected checks with strict skip handling, reusing the Cargo cache and
redirecting CLI state and logs into temporary directories.

Provide the tools required by the printed plan before running the checker: the
pinned Rust toolchain on PATH (plus MSRV and the Windows target when Rust
changes select them), a configured WSL distro for Windows implementation runs,
Bash/Zsh/fzf/zstd/bat/tmux for shell fixtures, Vim/Neovim for editor fixtures,
and Playwright's Chromium runtime when docs have not already been checked. The
checker only restores locked npm packages when running docs locally; it never
installs system tools or pushes commits.

When the plan includes Python linting, the Linux worker checks for Ruff before
creating the checkout. On x86-64 Linux (including WSL), install the
checksum-verified CI version with the command below. It won't overwrite an
existing binary. Make sure `~/.local/bin` is on PATH so staged checks use it too.

```sh
sh .github/workflows/scripts/linux/install-ruff.sh --local
```

Fix any selected local failures before pushing. Review the printed
`REMAINING CI` list for full builds, integration jobs, or publishing left to
CI, and follow the [exact commit's CI results](ci-and-releases.md#reading-a-run)
through completion after pushing.

### Local npm TLS failures

If a local TLS error blocks npm from restoring locked dependencies inside the
temporary snapshot, documentation checks are **unavailable** rather than failed
and do not have to block a push when every other selected local check passes
and GitHub CI will run the docs job for that exact commit.

After confirming the TLS error, record it explicitly for that exact commit (in
PowerShell):

```powershell
$commit = git rev-parse HEAD
python .github\workflows\scripts\pre-push.py --npm-tls-unavailable $commit
```

The coordinator skips npm install and docs checks, prints `UNAVAILABLE` instead
of a pass, and forwards that same status from Windows to WSL while running all
other selected checks (including docs-only commits without provisioning WSL).

Reserve this flag strictly for confirmed local npm TLS failures, never for
missing packages, auth errors, build errors, or failing tests. Never pass
`--docs-checked` for an unavailable check or disable TLS verification; report
the local gap and follow GitHub's required docs job and Pages deployment to
completion.

## Staged hook checks

Run extended staged guards from the repository root with:

```sh
DOTFILES_HOOKS_FULL=1 sh hooks/pre-commit
```

`true` and `yes` also enable full mode (export the variable before `git commit`
to run it on commit). Guards are selected by staged paths (including deletions
and both sides of renames):

| Trigger | Default pre-commit (`check-ci-guards.sh`) | Additional `DOTFILES_HOOKS_FULL=1` coverage |
|---|---|---|
| Rust/build inputs | `cargo fmt` and host Clippy (`check-rust.sh`) | Windows GNU-target Clippy when available, then full Rust tests |
| `conf/*.toml`, `symlinks/`, `system/`, or `packages/` | Fast typed configuration validation | `config_drift` integration test |
| Cargo inputs or deny policy | Wildcard dependency guard | Available `cargo-deny` checks |
| Shell, hook, or package recipe paths (`packages/*/PKGBUILD`, `packages/*/*.install`) | Available ShellCheck on affected inputs | None |
| PowerShell (`*.ps1`, `*.psm1`, `*.psd1`) paths | Available PSScriptAnalyzer on affected inputs | None |
| Python (`*.py`, `symlinks/local/bin/code-insiders`) or Lua (`*.lua`) paths | Available Ruff (lint + format check) and Luacheck on affected inputs | None |
| Quickshell QML/JS (`symlinks/config/quickshell/**/*.{qml,js}`, `tests/desktop/quickshell/qml/tst_*.qml`) | Available Qt 6 `qmllint` on affected inputs | None |
| Structured (`*.json`, `*.toml`, `*.yml`, `*.yaml`, `*.xml`, `fonts.conf`, `nuget.config`) paths | Zero-dependency JSON/JSONC, TOML, YAML, and XML validation | None |
| Wrappers or their tests | Wrapper parity contract (`tests/wrapper/test_parity.py`) | Linux wrapper tests |
| GitHub Actions workflows or CI policy scripts | Available `actionlint`, CI workflow contract checks, and release publishing invariants | None |
| Markdown (`*.md`) or skill (`.agents/skills/`, `AGENTS.md`) paths | Staged doc link checks and skill metadata validation | None |

Rust and CI guards share a single lazily exported index snapshot per commit
(ignoring unstaged edits and untracked files), release guards read the staged
workflow directly, and builds reuse the Cargo cache. The verifier and pattern
files themselves load from the working tree, so review edits to them separately.

Running `sh hooks/check-ci-guards.sh` runs the fast targeted guards directly
(omitting `config_drift`, `cargo-deny`, and wrapper tests without full mode).
Neither hook invocation replaces [committed verification](#committed-verification).

### Sensitive-pattern scanning

[check-sensitive.sh](https://github.com/sneivandt/dotfiles/blob/main/hooks/check-sensitive.sh)
scans newly added lines from `HEAD` to the index (or an empty tree on an
initial commit) using case-insensitive extended regexes, redacting matches in
diagnostics and failing on malformed pattern or allowlist rules even on an
empty diff.

Update [sensitive-patterns.ini](https://github.com/sneivandt/dotfiles/blob/main/hooks/sensitive-patterns.ini)
to detect new patterns and
[sensitive-allowlist.ini](https://github.com/sneivandt/dotfiles/blob/main/hooks/sensitive-allowlist.ini)
for narrow safe spans (allowlist entries redact only the matched span before
scanning the rest of the line; add synthetic tests proving a secret elsewhere on
the same line is still caught). Existing exceptions cover Action pins,
checksums, `test.local` fixtures, and GitHub SSH syntax, not general
`example.com` addresses.

Because the scanner does not inspect history, binaries, or arbitrary encodings,
follow [Secrets](../guides/security-and-trust.md#secrets). Keep hook scripts
POSIX `sh`-compatible, cover partial staging, renames/deletions, unusual
filenames, and empty diffs, and run integration tests only via
[Wrapper and hook tests](testing.md#wrapper-and-hook-tests) rather than against
your own checkout.

### Full commit-hook suite

Run the full pre-commit integration suite from the repository root:

```sh
python3 -B tests/hooks/test_git_hooks.py
```

The script initializes a disposable temporary Git repository, copies `hooks/`
into it, and creates its test commits there so the caller's checkout is never
modified.

After pushing, [check CI and publication](ci-and-releases.md#reading-a-run)
for the exact commit you sent.
