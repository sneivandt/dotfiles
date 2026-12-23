---
title: Startup problems
description: Check why dot runs Graphviz or isn't found, fix a rejected wrapper download, and diagnose CLI self-update or Cargo build errors.
---

# Startup problems

If the command fails before the CLI starts, **use the terminal error**.
There may be no new run log. Don't run `dot` alone to test a fix:
that requests a full update.

- [Command not found or Graphviz runs](#dot-is-missing-or-runs-graphviz)
- [Download or verification failed](#wrapper-download-fails)
- [CLI stayed on the old version](#cli-does-not-self-update)
- [Source build failed](#cargo-build-fails)

If the CLI did start, check for a [missing profile](troubleshooting.md#no-profile-selected),
[invalid configuration](troubleshooting.md#configuration-does-not-parse),
or a [failed task](troubleshooting.md#read-the-failed-run).

## Dot is missing or runs Graphviz

Both programs use the name `dot`. Check which one your shell finds, then
ask the installed launcher for its version **by path**. Even a version
check can download a missing CLI through the checkout's wrapper.

<PlatformCommands>
<template #linux>

```sh
command -v dot
~/.local/bin/dot --version
```

</template>
<template #windows>

```powershell
Get-Command dot -All
& "$HOME\.local\bin\dot.cmd" --version
```

</template>
</PlatformCommands>

- **The direct path prints a version starting with `dotfiles`:** the
  launcher works. Open a new login shell and check [PATH](../reference/path.md)
  if the command is still missing. If Graphviz comes first, use the full
  path to choose between them. The `dotfiles` shell alias can resolve to
  the same `dot` command.
- **The launcher is missing or calls the wrong checkout:** from the
  intended checkout, [preview Launcher and PATH together](../reference/launcher.md#preview-and-apply).
  If you moved the checkout, [repair the other links too](remove-or-move-dotfiles.md#move-a-checkout).
- **The wrapper starts but rejects a download:** [check the error](#wrapper-download-fails)
  before changing PATH or reinstalling the launcher.

## Wrapper download fails

| Error | Check |
|---|---|
| Cannot resolve a release repository | The checkout's GitHub `origin` or configured release publisher |
| Latest release/download unavailable | DNS, proxy, HTTPS access, rate limits, and whether that publisher has releases |
| Unsupported architecture | Published assets support Linux x86-64/AArch64 and Windows x86-64 |
| Missing checksum or checksum mismatch | The matching release asset/checksum file; never execute a failed download |
| Provenance verification failed | GitHub CLI, authentication, network access, and the verification error |
| Binary cannot execute | OS/architecture, Linux executable permission, and local file-access policy |

Forks never silently fall back to upstream binaries. If your fork has no
releases, configure an explicit publisher or build from source following
[Using a fork](quickstart.md#using-a-fork).

If the wrapper reports `gh not found`, it stops without installing the
download. Install GitHub CLI and retry, or
[build from your reviewed checkout](../development/contributing.md#source-builds).
If GitHub CLI is already installed, verify it can access the release repository.
A valid checksum does not replace
[build provenance verification](../reference/wrapper-and-self-update.md#build-provenance-verification),
so do not disable provenance checks to clear an unexplained error.

Wrappers clean up failed downloads automatically. Never delete the checkout or
wipe `bin/`; if you must move one stale binary aside, confirm no run is using
it first.

## CLI does not self-update

Check which binary you're running. Only a release binary in the selected
checkout's `bin/` directory checks for new versions, and only during updates
and removals. It keeps its original publisher even if you change the Git
remote or wrapper settings.

A preview reports new versions without installing them. Release metadata
can be up to ten minutes old. If you see no check at all, look for
`DOTFILES_SKIP_SELF_UPDATE=1`. See [CLI self-update](../reference/wrapper-and-self-update.md#cli-self-update).

A release lookup failure lets the current CLI continue; a download or
verification failure stops the run. If self-update was interrupted, wait for
any active run to finish, then run the checkout wrapper with `--version` so it
can recover a working binary offline. Each recovery probe allows 30 seconds
for a successful `--version` response with a single line such as
`dotfiles v2026.01.01-1`. The shell wrapper uses GNU `timeout` from coreutils.
If the installed binary fails this check, the wrapper tries the backup.
If both fail, keep both files and inspect `bin/` before retrying.

Release discovery checks `GH_TOKEN`, then `GITHUB_TOKEN`, then an unattended
saved GitHub CLI login. Fix or unset an expired explicit token (denied credentials
never fall back anonymously), or wait out IP rate limits / run `gh auth login`.
For Linux desktop keyring credentials, see
[Build provenance verification](../reference/wrapper-and-self-update.md#build-provenance-verification).

## Cargo build fails

Check the [build prerequisites](../development/contributing.md) and read the
first compiler or linker error rather than only the wrapper's final status.

Run the [source-build command](../development/contributing.md#source-builds) to
compile and verify the binary version without applying configuration. Avoid
copying an old binary into `bin/` to mask a build error.
