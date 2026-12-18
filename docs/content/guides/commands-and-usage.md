---
title: Commands and usage
description: Preview an update with dry-run, select tasks, inspect a home link, read a failed run, or see what removal leaves installed.
---

# Commands and usage

**Use `dot -n` to preview. Running `dot` alone syncs and applies an update.**
Review [overlay scripts](#dry-run-scope) first: even a preview can run them.
If you just edited a file that an application reads through a home link,
reload the application instead. If an update failed, [read that run](#logs)
before trying again.

These examples use the installed [launcher](../reference/launcher.md)
(`dotfiles` also works). Before installation, use the
[wrapper for your platform](getting-started.md#3-preview-the-selected-work).

## Everyday commands

| What do you want to know? | Command |
|---|---|
| [Which tasks apply here?](#discover-tasks) | `dot list` |
| [Where does the Git link point?](#inspect-a-managed-path) | `dot explain .config/git/config` |
| [Are the declarations and sources valid?](#check-configuration) | `dot check` |
| [What would change in my home links?](#select-tasks) | `dot -n -o symlinks` |
| [What would change without pulling new commits?](#update) | `dot -n --no-git-sync` |
| [What ran last?](#logs) | `dot log` |
| [What would removal leave behind?](#remove-integrations) | `dot remove -n` |
| [Which options does update accept?](../reference/cli-reference.md#command-options) | `dot help update` |

If you haven't [saved a profile](profiles-and-categories.md#resolution-priority),
add `-p base` or `-p desktop` when listing tasks, viewing a graph, inspecting
a path, or [running unattended](#unattended-runs). Interactive updates,
removals, and checks can prompt you and remember your answer.
See the [CLI reference](../reference/cli-reference.md) for flags, output
formats, and exit codes.

## Discover tasks

A task groups related changes. One Symlinks task can create dozens of home
links. The list groups tasks by command. Use the name in the **Selector**
column to [narrow a run](#select-tasks).

```sh
dot list --all    # include inactive tasks
dot graph update  # see which tasks wait for others
```

Neither command tests installed tools or predicts changes. A listed task
can still skip if a tool is missing. With an existing binary, discovery
runs no tasks or overlay scripts, takes no run locks, writes no log, and
saves no selections. See [Task reference](../reference/task-reference.md)
for what each task owns.

## Inspect a managed path

Give `dot explain` the **destination**, not the source in the checkout.
Use an absolute path or a path relative to your home directory, such as
`.config/git/config`. Use the same profile and overlay as the update
you're investigating. Read **Source** to find the file to edit and
**Update** to decide what to do next.

| Update says | What to do |
|---|---|
| `already linked` | Edit the source. If Git ignores a setting, [check which value wins](../reference/git-config.md#check-which-value-wins). |
| `create managed link` | [Preview the Symlinks task](#select-tasks) to see every link it would create. |
| `blocked` | Read the reason. For an occupied destination, [back it up](getting-started.md#back-up-and-restore-a-file) before moving it aside. Repeat the lookup. |

An inactive declaration belongs to another profile or platform. For a
linked directory, look up the directory itself, such as `.config/nvim`,
not a file inside it. On Linux you can also inspect a system file with
`dot explain /etc/pacman.conf`. A lookup doesn't start tasks or write a
run log. See [Explain](../reference/cli-reference.md#explain) for JSON
output and path resolution.

## Update

Choose whether to pull new commits **before** previewing. A preview can
query the remote, but it can't show the effects of configuration it hasn't
fetched. Even a preview can [execute overlay scripts](#dry-run-scope).

| Goal | Preview | Apply after review |
|---|---|---|
| Use the current checkout and overlay | `dot -n --no-git-sync` | `dot --no-git-sync` |
| Sync and apply the latest configuration | `dot -n` | `dot` |

1. Check the profile and overlay in the header. Read the planned actions,
   skips, and failures. If a file blocks a home link, [inspect that path](#inspect-a-managed-path)
   and preview again after resolving the conflict.
2. **On Arch, installing one missing package can upgrade the system.**
   Apply only the scope you reviewed: remove `-n` (or `--dry-run`) and
   keep your other options. The CLI checks current state again.
3. Read the [summary](#console-output). If an expected change is missing,
   repeat the preview with `--verbose` to include unchanged tasks.

### Dry-run scope

A dry run doesn't apply the planned changes. It still reads your machine
and calls external tools. Review [overlay scripts](../reference/overlay-scripts.md#script-protocol)
first: even their checks execute code as your user. The CLI can't enforce
read-only behavior.

The wrapper can download or build the CLI. The CLI can query GitHub and
read release caches, but won't replace itself or write those caches.
It locks the checkout, home, and any active Git overlay, writes a run log,
and can save a prompted profile choice or an explicit overlay path.

### Update lifecycle

An update can change both the CLI and the configuration it runs:

| Stage | What happens |
|---|---|
| Wrapper bootstrap | Downloads a verified CLI if needed, even before help or a preview; see [Wrapper bootstrap](../reference/cli-reference.md#wrapper-bootstrap) |
| CLI self-update | Before selecting update or removal tasks, an eligible binary checks for a newer release. Outside a preview, it [verifies the download](security-and-trust.md#release-downloads), installs it, and restarts. |
| Selected tasks | The repository task fetches and fast-forwards the checkout and any active Git overlay, then the remaining tasks apply configuration |

When a sync advances the checkout, linked settings can change immediately
and the CLI reloads the new configuration before later tasks run. A
preview never fetches or merges. If sync fails, inspect the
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

Use `-o` (`--only`) to include whole tasks or `-s` (`--skip`) to exclude
them. For example, after changing the [home link declarations](configuration-basics.md#making-a-configuration-change):

```bash
dot check -o symlink-sources
dot -n -o symlinks
```

The check looks for source problems, including in inactive categories.
The preview compares **all active home links** with your machine. If the
plan is right, `dot -o symlinks` applies just those links. Repeat the
[lookup](#inspect-a-managed-path) to confirm the intended source is linked.

Separate selectors with commas or repeat the option. For example,
`dot -n -o symlinks,git-hooks` previews both tasks. By contrast,
`dot -n -s packages` previews everything except the native package task.
That still leaves AUR packages and other installers in scope.

### Include prerequisites

Selecting a task doesn't automatically select its prerequisites. If you
omit a required task, dotfiles warns and assumes it succeeded. To include
both required tasks and tasks that normally run first, inspect the
[expanded graph](../reference/task-reference.md#scheduling-model) before previewing:

```bash
dot graph update -o systemd --with-deps
dot -n -o systemd --with-deps
```

For systemd, expansion can add package installation, AUR setup, custom
recipe preparation, home links, and the launcher. For Git hooks, it can
add a repository sync. Exclusions apply last. Only updates and their
graphs accept `--with-deps`.

### Unattended runs

In scripts or CI, specify the profile explicitly, disable interactive prompts,
and fail on skipped work if a complete run is required:

```bash
dot -n -p base --non-interactive --fail-on-skip
```

Remove `-n` only when you're ready to apply the full base profile.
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

Run `dot check` to validate declarations, source paths, and local APM
plugins in the checkout and active overlay. To find out whether packages,
links, or services are installed, preview the relevant update task instead.

Checks don't have a dry-run mode. They take run locks, write a log, and can
save a prompted profile choice or an explicitly selected overlay. Task
filters can't bypass syntax or schema errors at startup.

Configuration warnings fail the diagnostics check. If Agent Package Manager
is missing, plugin validation skips. In CI or with `--fail-on-skip`, that
skip fails the command.

See [Validation tasks](../reference/task-reference.md#validation-tasks)
to narrow a check or find out which sources it inspects.

## Logs

When something goes wrong, run the log command printed at the end of the failed
run, or browse recent history directly:

```sh
dot log     # newest run
dot log -l  # history and stable run IDs
```

Copy the ID from the list into `dot log --id <run-id>`. That ID still
points to the same run after a retry. If the CLI restarted or delegated
work to an elevated process, add `--tree` to the parent lookup. For one
task instead, follow [Read the failed run](troubleshooting.md#read-the-failed-run).

Review logs for private paths, settings, and tool output before sharing
them. The [log reference](../reference/cli-reference.md#logs) covers filters,
raw JSON Lines records, retention, and storage paths.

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
dot remove -n
```

If your saved choices have changed, specify the original profile and overlay
on the command line. An explicit overlay path becomes the saved choice even
in a preview. Drop `-n` only after checking the plan.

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

Before deleting or moving the checkout, verify that no links still point
into it. If you reinstall later, the independent copies will block new
links. Preserve any edits and move only the copies you want to replace
aside before previewing again.

## Move a checkout

Keep your checkout in a permanent directory whenever possible. Moving the
folder does not automatically retarget existing home symlinks or the launcher,
and `dot remove` is not a relocation tool. The steps below assume an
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
   ./dotfiles.sh -n --no-git-sync -o launcher,symlinks,git-hooks,completions
   ```

   On Windows:

   ```powershell
   .\dotfiles.ps1 -n --no-git-sync -o launcher,symlinks,git-hooks,completions
   ```

4. Review each reported conflict before touching it. The symlinks task leaves
   links pointing to old locations alone rather than overwriting them. Confirm
   each old target with `readlink` on Linux (or `Get-Item` with `LinkType` and
   `Target` on Windows), then move only the obsolete symlink itself aside.
   Never move or delete the underlying directory contents reached through a
   link or junction, and preserve unrelated files or modified hooks and
   launchers.
5. Re-run the preview until it proposes the new paths cleanly with no
   unresolved conflicts, then run the same command without `-n` (keep
   `--build` right after the wrapper name if you build from source). Open a new
   shell and repeat the
   [verification checks](getting-started.md#5-verify-the-installation).

Keep the old sources and backups until the relocated links, launcher, and
affected applications are all working cleanly. Custom scripts and application
settings may still contain hardcoded absolute paths that this scoped update
does not rewrite.
