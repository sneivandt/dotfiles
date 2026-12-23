---
title: Security and trust
description: Understand trust boundaries, verified downloads, elevation, private overlays, and the privacy of logs and secrets.
---

# Security and trust

If you only want to inspect the setup, read the
[declarations](../reference/configuration-files-and-paths.md#files-and-paths) and the files they point to.
You don't have to run anything. The wrapper can download a binary even for
help, and a preview can execute private overlay scripts with your permissions.

Before running setup, review both the code and the
[defaults that affect your machine](quickstart.md#2-review-the-configuration).
Verifying a CLI download doesn't tell you whether you want its configuration.

## Trust boundaries

| Action | What to review first |
|---|---|
| Run a wrapper | Check the wrapper and its release publisher. Verification authenticates the download, not every dependency. |
| Preview an overlay | Read its script declarations and the scripts they invoke. Even the probes run with your account access. |
| Apply an update | Confirm the profile, overlay, destinations, package sources, and tools on PATH. Back up important files. Removal won't restore them. |
| Sync a checkout | Shell settings, editor configuration, and hooks can become live as soon as their sources change. To stay on reviewed sources, use `--no-git-sync` for both preview and apply. |
| Approve elevation | Check which task needs privileges. Task selection limits what is scheduled, not what an external installer can do. |
| Enable a service or timer | Check what it will do after dotfiles exits, including [automatic file cleanup](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-home-tmp.service). |
| Share diagnostics | Read the excerpt for private paths, arguments, or tool output before posting it. |

### Git identity and push URLs

The [shared Git config](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config)
sets my name and email, rebases on pull, and rewrites HTTPS pushes to
GitHub to use SSH. [Replace the file in an overlay](private-overlays.md#replace-an-application-file)
before adopting it. In each repository, check the identity and push
destination without committing or contacting the remote:

```sh
git config --show-origin --get user.name
git config --show-origin --get user.email
git remote get-url --push origin
```

Expect your own name and email. A successful HTTPS clone doesn't mean
you can push over SSH. An explicit push URL takes precedence over the rewrite.

### Git templates

The shared configuration sets `init.templateDir`. New clones and repositories
copy [personal hooks](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/git/templates/)
that call helpers in the linked template directory. These are separate from
the [hooks in this checkout](../reference/git-hooks.md).

**After a merge or rebase, the hooks can delete local branches** merged
into the default branch of `origin`, not necessarily your current branch.
The [cleanup script](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/clean-merged-branches)
protects branches checked out in worktrees and never deletes remote branches.
Review the [push hook](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/pre-push)
too: it exempts GitHub repositories whose owner matches `github.user` or
the fallback `github.username`. That's a local name check, not a permission check.

### Automatic file cleanup

The [Linux unit list](https://github.com/sneivandt/dotfiles/blob/main/conf/systemd-units.toml)
selects two daily user timers. Both can catch up after a missed run.
The preview shows changes to the timers, **not the files they'll delete**.

- **Both Linux profiles:** [clean-home-tmp](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-home-tmp.service)
  searches inside `~/tmp`, including subdirectories. It deletes files,
  symbolic links, and empty directories only when the modification, metadata
  change, and access times are all at least eight full days old.
- **Arch desktop:** [clean-screenshots](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/systemd/user/clean-screenshots.service)
  deletes regular files directly in `~/screenshots` whose names match
  `YYYYMMDD-HHMMSS-PID.png` and whose modification times are at least
  31 full days old. The date in the filename doesn't determine age.

To opt out, replace the timer's bare name in the unit list with a
[disabled unit declaration](../reference/systemd-units.md#configuration)
or override it in your private overlay. Set `enabled = false` for
`clean-home-tmp.timer` or `clean-screenshots.timer` as appropriate.
Preview **all** selected units before applying. Simply deleting the entry
or switching profiles won't stop an already enabled timer.

## Release downloads

Both the [Linux](https://github.com/sneivandt/dotfiles/blob/main/dotfiles.sh)
and [Windows](https://github.com/sneivandt/dotfiles/blob/main/dotfiles.ps1)
wrappers download the matching release binary and its SHA-256 checksum file
over HTTPS, rejecting any mismatch before accepting the file. The CLI's
[self-update path](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/dotfiles/self_update.rs)
verifies downloads the same way before swapping binaries.

A matching checksum says the bytes match the publisher's checksum file. It
doesn't independently identify the publisher. Build provenance is a separate
check: the attestation identifies the build, and the verifier requires it to
come from the expected repository. Neither check reviews the code for you.

Verification runs when downloading a release rather than continuously
monitoring binaries already on disk. Passing `--build` compiles the local
checkout and its dependencies instead of checking a release attestation.

### Build provenance verification

Wrappers download releases from the GitHub repository named by `origin`
unless you set `DOTFILES_RELEASE_REPO`. An installed binary keeps using
its original publisher for self-updates, even if you change the remote.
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
[Wrapper download fails](startup-problems.md#wrapper-download-fails).

## Elevation

Launch dotfiles from your normal user account. Starting it from an elevated
shell gives the whole run those privileges; dotfiles doesn't drop them.

On Linux, dotfiles reuses cached sudo credentials or asks for them in the
foreground. On Windows, only the Developer Mode task runs in a separate
Administrator process. Home links and registry settings still belong to
your original account, even if you approve UAC with another account.
Dotfiles doesn't prompt for elevation in unattended runs or CI.

If you decline, tasks requiring that authorization don't run. Their blocking
dependents can't proceed, but independent tasks can. `--fail-on-skip` (also
enabled by CI) makes unavailable privileges a failure. On Windows, a parent
row saying `ran in elevated session` means the child **did** run the task;
inspect its linked log. See [Windows and WSL](windows-and-wsl.md) for symlink
requirements.

## Private overlays

A private overlay layers personal configuration onto the public repo; it does
not isolate or sandbox that code. Verify which overlay is active before
applying changes or sharing output, and review both its TOML declarations and
any files it deploys into shells, editors, or AI agents.

Only an overlay's `conf/scripts.toml` can define script tasks. Read the script
it names before an update **or removal** preview: the CLI executes the script
to check state. `--check`, `--check-remove`, and `--dryrun` are requests, not
restrictions. A script can still write files, call the network, or log secrets.

Path validation restricts managed resources like home-relative symlinks and
`/etc` destinations, but it cannot confine arbitrary external commands. See
[Private overlays](private-overlays.md) for setup, merging, and script
requirements.

## Secrets

Never place credentials, private keys, tokens, connection strings, or private
machine/overlay details in tracked files, examples, test fixtures, or public
uploads.

The [pre-commit scanner](../development/pre-push-verification.md#sensitive-pattern-scanning)
checks newly staged lines against known patterns. A match blocks the commit
and is redacted **in the report**; you still need to remove it from the staged
content. A passing scan does not clear the history, binaries, or unrecognized
secrets.

### Sharing logs

Treat every log file as potentially sensitive, even when the terminal summary
looks harmless. By default, command diagnostics keep stdout and stderr for
failed commands plus stderr for successful ones (and callers can opt in to full
stdout), and domain or overlay messages can include private paths and output.

For a support request, start with the command name, platform, task, and
error message. Omit private paths, account names, and configuration values.
If you need more context, [read the failed run](troubleshooting.md#read-the-failed-run)
locally rather than uploading the whole log.

On Unix, new log directories are created with mode `0700`, and new log files
and lock sidecars with `0600` (further narrowed by your umask); permissions on
existing files are not retroactively changed. On Windows, logs inherit normal
filesystem ACLs.

If a real secret ever reaches a commit or shared log, **revoke or rotate it
immediately**: removing the latest copy does not erase Git history, artifacts,
or downstream copies. Coordinate any history cleanup afterward.

## Dependency and CI controls

A green [CI run](../development/ci-and-releases.md) confirms that the checks
selected for that commit passed. Coverage uploads are informational, and
[mutation testing](../development/ci-and-releases.md#on-demand-mutation-testing)
runs on demand without blocking releases. The dependency workflow
runs weekly or on demand; configure Dependabot and alerts separately.

[Release publication](../development/ci-and-releases.md#release-selection)
requires passing same-repository push CI on `main` for the exact tested commit.
Releases use scoped permissions, checksums, and build attestations that must be
verifiable before publication completes. Even so, these controls don't defend
against every compromised maintainer, dependency, or workflow.

The repository keeps workflow permissions minimal, pins external GitHub Actions
to full commit SHAs, and tests error reporting, idempotency, and previews using
synthetic secrets and isolated fixtures rather than private overlay excerpts.
See [Contributing](../development/contributing.md) and
[Testing](../development/testing.md) for the maintainer checklists and
verification setup.

## Reporting a vulnerability

Never post credentials, private configuration, or sensitive exploit details in a
public issue. Check the repository's
[Security page](https://github.com/sneivandt/dotfiles/security) for a private
reporting channel first; if none is listed, ask how to reach the maintainer
privately without including sensitive details.
