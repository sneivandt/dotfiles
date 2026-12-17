---
title: Commands and usage
description: Preview changes with dry-run, apply configuration, select tasks, explain home symlinks, interpret results, and inspect failed runs.
---

# Commands and usage

**Running `dotfiles` on its own applies an update.** Start with a preview
to see what would change. Even a preview can [run overlay scripts](#dry-run-scope).
If the last update failed, [read that run](#logs) before trying again.

These examples use the installed launcher. Before installation, use the
[Linux or Windows wrapper](getting-started.md#3-preview-the-selected-work).
For exact flags, environment variables, and exit codes, see the
[CLI reference](../reference/cli-reference.md).

## Everyday commands

| Goal | What to run |
|---|---|
| [Find tasks for this machine](#discover-tasks) | `dotfiles list` |
| [Inspect one home link or system file](#inspect-a-managed-path) | `dotfiles explain .config/git/config` |
| [Validate declarations and sources](#check-configuration) | `dotfiles check` |
| [Preview just the home links](#select-tasks) | `dotfiles -n -o symlinks` |
| [Preview an update](#dry-run-scope) | `dotfiles -n` |
| [Sync and apply](#update) | `dotfiles update` |
| [Read the latest run](#logs) | `dotfiles log` |
| [Preview removal](#remove-integrations) | `dotfiles remove -n` |

`-n` means `--dry-run`, `-o` means `--only`, and `-s` means `--skip`.
For example, `dotfiles -n -s packages` previews an update without the
native packages task.

**Before applying**, check the profile and overlay in the preview header.
To stay on the checkout you reviewed, add `--no-git-sync` to **both**
preview and apply. Otherwise, the update can fetch newer configuration.
On Arch, installing a missing package can also upgrade the system.

If you haven't [saved a profile](profiles-and-categories.md#resolution-priority),
specify one when listing tasks, inspecting a path, or
[running unattended](#unattended-runs). For example, `--profile base`
selects the terminal setup for one run. Interactive updates, removals, and
checks can prompt you and remember your answer.

## Dry-run scope

A dry run shows planned changes without applying them. It still reads your
machine and **can run code from your overlay**. Review the scripts first.

| Activity | What a preview still does |
|---|---|
| Wrapper bootstrap | Can download a CLI binary, or build one with `--build`, before the CLI starts |
| CLI release check | Can read local caches and query GitHub; does not replace the binary or write release caches |
| Repository task | Can query remote refs without fetching or merging; omit it with `--no-git-sync` |
| Bookkeeping | Writes a run log and locks the checkout, home, and any active Git overlay |
| Selection | Can save an interactive profile choice or an explicit `--overlay` |
| Inspection | Reads host state and invokes external inspection tools outside a sandbox |
| Overlay scripts | Runs the script's [inspection or preview actions](../reference/overlay-scripts.md). The script can ignore the requested mode. |

## Discover tasks

A task groups related changes. One Symlinks task can create dozens of home
links. With an existing binary, `dotfiles list` shows which tasks apply to
your profile and platform without probing the machine for changes, executing
overlay scripts, locking the checkout, writing a log, or saving selections.

```sh
dotfiles list --all    # include inactive tasks
dotfiles graph update  # see which tasks wait for others
```

A listed task can still skip if a tool is missing. The graph shows ordering,
not what will change. See
[Task reference](../reference/task-reference.md) for what each task owns and
[Task discovery output](../reference/cli-reference.md#task-discovery-output)
for graph markers and structured output formats.

## Update

If you edited a file an application already reads through a link, reload
the application instead. Run an update to pull new configuration, install
missing software, or apply changes to [declarations](configuration-basics.md).

1. Preview the update. Read the planned actions and check any skips or failures.
   If a file blocks a home link, [inspect the path](#inspect-a-managed-path)
   and [back it up](getting-started.md#back-up-and-restore-a-file) before moving
   it aside. Preview again.
2. When the plan matches your intent, repeat the command without `-n` or `--dry-run`.
   Keep the same profile, overlay, and task filters.
3. Check the [summary](#console-output). If you expected a change but can't
   see it, repeat the preview with `--verbose` to include unchanged tasks.

### Update lifecycle

An update can change both the CLI and the configuration it runs:

| Stage | What happens |
|---|---|
| Wrapper bootstrap | Downloads a verified CLI if needed, even before help or a preview; see [Wrapper bootstrap](../reference/cli-reference.md#wrapper-bootstrap) |
| CLI self-update | Before selecting update or removal tasks, an eligible binary checks for a newer release. Outside a preview, it [verifies the download](security-and-trust.md#release-downloads), installs it, and restarts. |
| Selected tasks | The repository task fetches and fast-forwards the checkout and any active Git overlay, then the remaining tasks apply configuration |

A preview cannot inspect commits it hasn't fetched. When a sync advances the
checkout, linked settings can change immediately and the CLI reloads the new
configuration before later tasks run. Apply always inspects current state;
it doesn't replay the preview. If sync fails, inspect the
[repository task](../reference/repository.md) before retrying.

Package installation ensures declared packages are present, not that every
application is at its latest version. See
[Package management](package-management.md#install-and-upgrade) for upgrades,
[Agent configuration](agent-configuration.md) for agent dependencies, and
[Application settings](application-settings.md#visual-studio-code) for editor
extensions and plugins.

### Control what advances

Routine updates rarely need extra flags, but you can pin specific stages when
needed:

| Control | Effect and limit |
|---|---|
| `DOTFILES_SKIP_SELF_UPDATE=1` | Keeps the current CLI version; wrapper bootstrap can still download a missing binary |
| `--no-git-sync` | Skips Git sync for the checkout and overlay; the CLI release check still runs |
| `--only <selectors>` | Runs only the named tasks without disabling startup checks; add `--with-deps` for prerequisites |
| `--skip apm` | Leaves agent deployments alone; settings fragments and the APM binary are separate |
| `--skip recipe-versions` | Keeps existing custom package pins; recipe preparation can still use them |

There is no single blanket offline switch.

### Select tasks

Find the task names in the list, then use them to narrow the preview. Here
we've chosen home links and Git hooks:

```bash
dotfiles list
dotfiles -n -o symlinks,git-hooks
```

Separate names with commas or repeat `-o`. A task excluded with
`-s` stays excluded even if you selected it by name. You can also use
a full task label. Case,
punctuation, and whitespace don't matter, but partial names, unknown names,
and selections that leave no tasks are errors.

You select whole tasks, not individual items. For example, `--only packages`
covers every selected pacman or WinGet package, but no AUR packages. To
inspect just one link, use [explain](#inspect-a-managed-path) instead.

**Dependencies aren't included automatically.** You can manage systemd units
without also installing packages. If you omit a required task, dotfiles warns
you and assumes it succeeded. To include prerequisites and tasks that normally
run first, inspect the expanded graph before previewing:

```bash
dotfiles graph update -o systemd --with-deps
dotfiles -n -o systemd --with-deps
```

For systemd, this can add package installation, AUR setup, custom recipe
preparation, home links, and the launcher. For Git hooks, it can add a
repository sync. You can still exclude individual tasks after expansion.
Only updates and their graphs accept `--with-deps`.

### Unattended runs

In scripts or CI, specify the profile explicitly, disable interactive prompts,
and fail on skipped work if a complete run is required:

```bash
dotfiles update --profile base --non-interactive --fail-on-skip --dry-run
```

Remove `--dry-run` only when you're ready to apply the full base profile.
Redirecting input or requesting JSON Lines output also disables prompts.
Setting the `CI` environment variable to any value, even false, disables
prompts **and** makes skipped work fail. Tasks that don't apply to this
platform or configuration never count as failures.

Run only one update, removal, or check at a time for a given checkout, Git
overlay, or home directory. This includes previews and separate clones.
You can still list tasks and read logs while a run is active.

## Console output

Start with the header to check the run mode, platform, and active selections.
Upgrade and sync notices appear below it. Tasks print as they finish, not
necessarily in configuration order. Read the indented actions as well as the
status: one task can change many files or packages.

| Status | Meaning |
|---|---|
| ✓ CHANGED or PASSED | Changes were applied, or a check passed |
| ~ PLANNED | A dry run found changes to make |
| ○ UNCHANGED | Already matches configuration; visible in verbose mode |
| ⊘ SKIPPED | Read the reason. If it says “ran in elevated session”, look in the child log. |
| ⊖ BLOCKED | A required task didn't succeed |
| ⊗ INTERRUPTED | Work stopped during cancellation |
| ✗ FAILED | An operation failed |

The spinner and completed task rows show elapsed time for steps lasting at
least two seconds. Add `--verbose` to see every duration, unchanged tasks,
and the reasons behind decisions. Use `--no-symbols` for text labels.
Quiet mode sends warnings, incomplete tasks, failure details, and recovery
hints to stderr. See [Command options](../reference/cli-reference.md#command-options)
for color and output controls.

The summary counts tasks, not individual actions. **Unchanged** means the task
already matched its declaration. Inapplicable and internal tasks stay out of
normal totals; **No applicable tasks** doesn't mean a check passed.

Here is an illustrative update that upgraded the CLI and synced the repository,
with all configured tasks already up to date:

```text
Update · desktop profile · Arch Linux

CLI upgraded · v2026.01.01-1 → v2026.01.01-2
Repository synced · reloading configuration

Tasks · 17 unchanged · 3.4s
```

The reload notice accounts for the sync; the summary doesn't count it again.
The duration spans the whole invocation. An exit code of 0 can include skipped
work: use `--fail-on-skip` when completeness matters. If a task failed or was
blocked, [read the failed run](troubleshooting.md#read-the-failed-run) before
retrying. Earlier changes stay in place.

## Check configuration

Run `dotfiles check` to validate declarations, source paths, and local APM
plugins in the checkout and active overlay. To find out whether packages,
links, or services are installed, preview the relevant update task instead.

Checks don't have a dry-run mode. They take run locks, write a log, and can
save a prompted profile choice or an explicitly selected overlay. Task
filters can't bypass syntax or schema errors at startup.

Configuration warnings fail the diagnostics check. If Agent Package Manager
is missing, plugin validation skips. In CI or with `--fail-on-skip`, that
skip fails the command.

See [Testing](../development/testing.md#cli-validation) for scoped validation
commands and analyzer prerequisites.

## Logs

When something goes wrong, run the log command printed at the end of the failed
run, or browse recent history directly:

```sh
dotfiles log                          # newest run
dotfiles log --list                   # history and stable run IDs
```

Copy the ID from the list into `dotfiles log --id <run-id>`. That ID still
points to the same run after a retry. If the CLI restarted or delegated
work to an elevated process, add `--tree` to the parent lookup. For one
task instead, follow [Read the failed run](troubleshooting.md#read-the-failed-run).

Review logs for private paths, settings, and tool output before sharing
them. The [log reference](../reference/cli-reference.md#logs) covers filters,
raw JSON Lines records, retention, and storage paths.

## Inspect a managed path

To see why dotfiles manages a path, ask for its declaration, permissions,
and proposed update and removal actions. Use a path relative to your home
directory or an absolute path. These Linux examples inspect a home link,
a system file, and the same home link in JSON:

```bash
dotfiles explain .bashrc
dotfiles explain /etc/pacman.conf
dotfiles explain .bashrc --format json
```

Read **Source** to find the file to edit and **Update** to see whether the
link already exists or something blocks it. An inactive declaration means
the path belongs to a different profile or platform. For a linked directory,
ask about the directory itself: use `.config/nvim`, not `.config/nvim/init.vim`.

Use the same profile and overlay as your updates. With an existing CLI
binary, this lookup starts no tasks and writes no log. See
[Explain](../reference/cli-reference.md#explain) for path resolution, collision
checks, and output fields.

## Shell completions

Open a new Zsh or PowerShell session after installing completions. Pressing
Tab asks the current CLI which tasks apply to the checkout, profile, and
overlay on your command line. It won't prompt for or save a profile.

For managed shell startup files, prompts, and aliases beyond the CLI itself,
see [Application settings](application-settings.md#shell-configuration).

## Interrupting a run

1. Press Ctrl-C once to stop scheduling new tasks and let the CLI shut down.
   It can terminate an in-flight subprocess; don't assume its work finished.
2. Press Ctrl-C a second time to request a force quit. In an interactive
   terminal, the confirmation prompt defaults to no.
3. Confirming (or pressing Ctrl-C again while the prompt is open) exits
   immediately. In non-interactive mode, the second Ctrl-C force-quits without
   prompting.

Neither graceful cancellation nor force quit rolls back completed changes.
A force quit can leave external installers running. Check for them before
[recovering from a partial update](troubleshooting.md#recover-from-a-partial-update).

## Remove integrations

If you're only changing the checkout's location, [move it](#move-a-checkout)
without removing integrations first.

Always preview removal using the same profile and overlay that originally
managed the integrations, while the source checkout is still available.
Review any [overlay scripts](private-overlays.md#overlay-scripts) first:
even a removal preview can execute them.

```bash
dotfiles remove --dry-run
```

If your saved choices have changed, specify the original profile and overlay
on the command line. An explicit overlay path becomes the saved choice even
in a preview. Drop `--dry-run` only after checking the plan.

| Removed integration | Result |
|---|---|
| Managed home links | Replaced with standalone copies of the current source files |
| Managed Git hooks and launcher | Deleted only if they still match their managed contents |
| Active overlay scripts | Run their removal action if the script's check finds managed state |

Home-link removals print as `copy <home path> from <source>`. **Remove is not
a rollback:** the copies contain the checkout's current contents, not whatever
existed before you installed dotfiles. Ordinary files, unrelated links, and
missing targets are untouched (pass `--copy-missing` to also create copies
at missing symlink targets). Keep the checkout intact until removal succeeds; see
[Symlinks removal](../reference/symlinks.md#removal) for metadata,
permission, and nested-link rules.

Packages, registry values, PATH entries, services, system files, file
permissions, login shell, Git and agent settings, completions, editor
extensions, and agent deployments stay in place. Review
[Remove tasks](../reference/task-reference.md#remove-tasks) before planning a
broader cleanup.

## Move a checkout

Keep your checkout in a permanent directory whenever possible. Moving the
folder does not automatically retarget existing home symlinks or the launcher,
and `dotfiles remove` is not a relocation tool. The steps below assume an
already-configured machine with its tools, profile, and overlay still intact:

1. Stop any running dotfiles commands and save work in applications that read
   linked configuration. Note your active profile and overlay, keep any local
   edits safe, and keep a recoverable copy of your sources. Move an ordinary
   checkout with your regular file tools, or use Git's worktree relocation flow
   for a linked worktree.
2. Open a terminal in the new checkout path. Update any `DOTFILES_ROOT`
   environment override still pointing to the old location (and update your
   overlay selection or `DOTFILES_OVERLAY` if the overlay moved too). Use the
   new checkout's wrapper rather than the old launcher.
3. Preview the path-dependent tasks with the same profile and overlay you used
   previously. On Linux:

   ```sh
   ./dotfiles.sh update --no-git-sync --only launcher,symlinks,git-hooks,completions --dry-run
   ```

   On Windows:

   ```powershell
   .\dotfiles.ps1 update --no-git-sync --only launcher,symlinks,git-hooks,completions --dry-run
   ```

4. Review each reported conflict before touching it. The symlinks task leaves
   links pointing to old locations alone rather than overwriting them. Confirm
   each old target with `readlink` on Linux (or `Get-Item` with `LinkType` and
   `Target` on Windows), then move only the obsolete symlink itself aside.
   Never move or delete the underlying directory contents reached through a
   link or junction, and preserve unrelated files or modified hooks and
   launchers.
5. Re-run the preview until it proposes the new paths cleanly with no
   unresolved conflicts, then run the same command without `--dry-run` (keep
   `--build` right after the wrapper name if you build from source). Open a new
   shell and repeat the
   [verification checks](getting-started.md#5-verify-the-installation).

Keep the old sources and backups until the relocated links, launcher, and
affected applications are all working cleanly. Custom scripts and application
settings may still contain hardcoded absolute paths that this scoped update
does not rewrite.
