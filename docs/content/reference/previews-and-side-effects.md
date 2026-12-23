---
title: Previews and side effects
description: Compare dry-run behavior with checks and lookups, including network access, saved choices, run logs and private script execution.
---

# Previews and side effects

**A preview is not read-only.** To inspect which tasks or paths are in
scope without running them, use `dot list`, `dot graph` or `dot why`.
To find out what would change on this machine, preview the relevant tasks.

## Command comparison

These effects start **after the CLI is available**. The
[wrapper](wrapper-and-self-update.md#wrapper-bootstrap) can download or
build a missing binary even for help. The table describes normal startup,
not a guarantee that a failed command reached every step.

| Command | Needs profile and TOML | Run locks and log | Can save choices |
|---|---|---|---|
| `up`, `rm` (including `-n`) | Yes | Yes | Yes |
| `check` | Yes | Yes | Yes |
| `list`, `graph`, `why` | Yes | No | No |
| `log`, help, version | No | No | No |

The [repository-only update](repository.md#sync-with-broken-configuration)
is the exception: no profile or valid TOML required. It can still save
an explicit overlay path. See [Saved selections](state-and-storage.md#saved-selections)
for which inputs persist.

| Command | Network and external tools | Overlay scripts |
|---|---|---|
| `up -n` | Can check releases, query remote refs and inspect installed tools | Check, then preview if needed |
| `up` | Can replace the CLI, fetch Git changes, install packages and run other tools | Check, then apply if needed |
| `rm -n` | Can check releases and inspect destinations | Removal check only |
| `rm` | Can replace the CLI but doesn't sync Git | Check, then remove if needed |
| `check` | Local validation can invoke [APM](apm-plugins.md). No CLI release check. | None |
| `list`, `graph`, `why` | Local configuration lookup. `why` also inspects the destination. | None |
| `log`, help, version | No release check or managed work. `log` reads local history. | None |

## Dry-run scope

A dry run (`-n` or `--dry-run`) doesn't apply the planned changes. It still
reads your machine and calls external tools. Review [overlay scripts](overlay-scripts.md#script-protocol)
first: even their checks execute code as your user. The CLI can't enforce
read-only behavior.

The wrapper can download or build the CLI. The CLI can query GitHub and
read release caches, but won't replace itself or write those caches.
An update preview doesn't fetch or merge, so it uses **local configuration**.
Applying later can pull different declarations. To keep Git at the reviewed
revision, use `--no-git-sync` for both steps. This isn't an offline mode.

`dot check` has no dry-run mode. A passing check validates the selected
inputs, not the installed state or the safety of a script.
