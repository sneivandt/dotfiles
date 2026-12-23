---
title: Wrapper and self-update
description: Check when dotfiles.sh and dotfiles.ps1 download the CLI, which publisher supplies a release, and when dot up or dot rm replaces the binary.
---

# Wrapper and self-update

The wrapper can **install a missing CLI** before any command, even a
preview or a version check. The CLI can **replace an existing release**
during an update or removal. A preview reports an available upgrade
without installing it.

## Wrapper bootstrap

From the checkout, ask the wrapper for the CLI version. **This can
download a binary**, but it doesn't require a profile or apply settings.
Invoke an existing binary directly to skip bootstrap.

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh --version
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 --version
```

</template>
</PlatformCommands>

The wrapper forwards your arguments to the CLI. If it needs to download
a binary, it checks the SHA-256 checksum, verifies build provenance
with `gh`, and checks that `--version` reports the requested release before
installing it in `bin/`. A checksum mismatch always stops the download from
being installed. See [Build provenance verification](#build-provenance-verification)
if the publisher or authentication is in doubt. The Linux shell wrapper uses
`flock` from `util-linux` to avoid concurrent installs.

### Which publisher supplies the binary?

The release publisher comes from Git's `origin` remote unless overridden by
`DOTFILES_RELEASE_REPO=owner/repo`; missing or unsupported remotes fail loudly
instead of falling back to another repo. Forks without published releases need
an explicit publisher override or a
[source build](../development/contributing.md#source-builds); see
[fork setup](../guides/quickstart.md#using-a-fork) for both options.
`--build` compiles from source for that single invocation only.

Release binaries embed their publisher for future self-updates, so changing
`origin` or `DOTFILES_RELEASE_REPO` later does not retarget an existing binary.
Normal development builds never self-update.

Once the [Launcher](launcher.md) and [PATH](path.md) tasks succeed, open
a new shell. The installed launcher in `~/.local/bin` delegates back to
your checkout rather than standing alone, so keep your checkout at a
stable path.

## Build provenance verification

To verify this repository's Linux release manually:

```sh
gh attestation verify bin/dotfiles --repo sneivandt/dotfiles
```

Use `bin/dotfiles.exe` on Windows. If the release came from a fork, substitute
that fork's name only if it is the publisher you intended to trust.

Install GitHub CLI before the first download. Both the wrapper and the
self-updater reject the download if GitHub CLI is missing or authentication,
checksum, or provenance verification fails. They leave any existing binary
in place. Alternatively, use `--build` to compile a checkout you've reviewed.

Setting `DOTFILES_SKIP_ATTESTATION=1` skips provenance checks in both paths;
the CLI's `--skip-attestation` flag applies only to self-update, not bootstrap.
Neither bypasses SHA-256 checksum verification. Avoid using either bypass to
work around an unexplained failure.

Automated GitHub CLI calls disable interactive prompts and Linux desktop keyring
access, including under WSL. A working interactive login may therefore fail
during verification. If your credentials live only in the keyring, supply
`GH_TOKEN` or `GITHUB_TOKEN` in the invoking environment, not in tracked
configuration or a shared diagnostic. See
[Wrapper download fails](../guides/startup-problems.md#wrapper-download-fails).

## CLI self-update

Updates and removals check for a newer CLI before selecting tasks. This
requires a release binary with an embedded publisher in the selected
checkout's `bin/` directory. The CLI can reuse release metadata for ten
minutes. Previews report a newer version without installing it or writing
release caches.

Neither filtering tasks nor skipping Git sync disables the release check.
To keep the current CLI, set `DOTFILES_SKIP_SELF_UPDATE=1`.

### What happens if the check fails?

The CLI allows ten seconds for release discovery, including GitHub login
lookup and retries. If discovery fails or times out, the current CLI continues.
Downloads have a separate timeout. When provenance verification is required,
the CLI checks for `gh` before downloading the checksum or binary.

A missing prerequisite, failed download, or failed verification stops the run.
After [release verification](../guides/security-and-trust.md#release-downloads), the CLI
checks the exact `--version` output both before and after replacement. If the
installed copy fails that check, it attempts to restore the backup. For an
interrupted replacement, see [CLI does not self-update](../guides/startup-problems.md#cli-does-not-self-update).
