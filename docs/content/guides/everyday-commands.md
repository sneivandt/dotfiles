---
title: Everyday commands
description: Preview and apply changes with dot up, then use dot log to see what changed, find previous updates, and diagnose a failed run.
---

# Everyday commands

Use [dot up](#update) to sync the checkout and apply your profile, and
[dot log](#logs) to see what happened. **Running `dot` alone applies an
update.** If your last run failed, read its log before trying again.

The command tells `dot` what to do. For example, `up` runs a series of
tasks, each responsible for one part of your setup. The Symlinks task
creates links in your home directory. The Packages task installs missing
software. In contrast, `log` reads a record of a previous run without
repeating any of its tasks.

To see where one file comes from, [inspect its path](#inspect-a-managed-path).
To update all your home links without installing packages,
[select the Symlinks task](#select-tasks). To stop managing links, see
[Remove integrations](#remove-integrations).

## Update

Start with a preview. Review [overlay scripts](#dry-run-scope) first:
even a preview can run them. If you haven't installed the launcher yet,
use the [checkout wrapper](quickstart.md#3-preview-the-selected-work).

```sh
dot up -n
```

Check the profile and overlay in the header, then read the planned changes,
skips, and failures. A preview can query Git but can't show the effects of
commits it hasn't fetched. To stay on the checkout you reviewed, add
`--no-git-sync` to **both** preview and apply.

When you're ready to sync and apply, remove only `-n`. Keep any profile,
overlay, or [task filters](#select-tasks) you used. On Arch, installing
one missing package can upgrade the system.

```sh
dot up
```

Read the [summary](#console-output) even on success: the CLI may have
skipped tasks.

## Logs

Read the latest run to see what changed, which tasks the CLI skipped,
and why a task failed:

```sh
dot log
```

**A preview gets its own log.** Reading logs doesn't create a new one.
If you've run a check or another preview since the update, find the run
you want by time and outcome:

| What to read | Command |
|---|---|
| Latest run with detailed diagnostics | `dot log -v` |
| Latest update attempt, excluding previews | `dot log -c up --mode apply` |
| Latest update preview | `dot log -c up --mode preview` |
| Recent updates, including previews | `dot log -l -c up` |
| All retained runs and their IDs | `dot log -l` |

### Find a failed update

Use the exact log command printed after the failure, or set `run_id`
to the **ID** from history. Unlike a row number, it still selects
the same run after a retry.

```sh
dot log --id "$run_id"
```

Check **Mode** in the history or look for `dry run` in the run header.
If a task was blocked, look for the prerequisite that failed. If the CLI
restarted or requested elevation, add `--tree` to the parent run's command
to include child logs. [Recover from a partial update](troubleshooting.md#recover-from-a-partial-update)
before retrying: earlier changes stay in place.

Check logs for private paths, settings, and tool output before sharing.
See the [log reference](../reference/cli-reference.md#logs) for task filters,
raw records, retention, and storage paths.

## Inspect your setup

If you haven't [saved a profile](profiles-and-categories.md#resolution-priority),
add `-p base` or `-p desktop` when listing tasks, viewing a graph, inspecting
a path, or [running unattended](#unattended-runs). Interactive updates,
removals, and checks can prompt you and remember your answer.
See the [CLI reference](../reference/cli-reference.md) for flags, output
formats, and exit codes.

### Discover tasks

The list groups tasks by command. Look under `up` for tasks that apply
settings, `rm` for those that remove integrations, and `check` for those
that validate configuration. The **Selector** column gives the name to
use on the command line to [narrow a run](#select-tasks).

```sh
dot list          # tasks for this profile and platform
dot list --all    # include inactive tasks
dot graph up      # see which tasks wait for others
```

Neither listing tasks nor viewing a graph tests installed tools or predicts
changes. A listed task can still skip if a tool is missing. With an existing
binary, discovery runs no tasks or overlay scripts, takes no run locks,
writes no log, and saves no selections. See [Task reference](../reference/task-reference.md)
for what each task owns.

### Inspect a managed path

If you changed a file an application already reads through a home link,
reload the application instead of running another update. To check which
source is linked, give `dot why` the destination relative to your home
directory or as an absolute path:

```sh
dot why .config/git/config
```

Use the same profile and overlay as the update you're investigating.
Read **Source** to find the file to edit and **Up** to decide what to do next.

| Up says | What to do |
|---|---|
| `already linked` | Edit the source. If Git ignores a setting, [check which value wins](../reference/git-config.md#check-which-value-wins). |
| `create managed link` | [Preview the Symlinks task](#select-tasks) to see every link it would create. |
| `blocked` | Read the reason. For an occupied destination, [back it up](quickstart.md#back-up-and-restore-a-file) before moving it aside. Repeat the lookup. |

An inactive declaration belongs to another profile or platform. For a
linked directory, you can look up a file inside it, such as
`dot why .config/nvim/init.vim`. Update and removal act on the whole
directory link. On Linux you can also inspect a system file with
`dot why /etc/pacman.conf`. A lookup doesn't start tasks or write a
run log. See [Why](../reference/cli-reference.md#why) for JSON
output and path resolution.

### Check configuration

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

## Update options

### Select tasks

Use `-o` (`--only`) to include whole tasks. Separate selectors with commas
or repeat the option. For example, to preview home links and Git hooks:

```sh
dot -n -o symlinks,git-hooks
```

This covers **all active home links** and the hooks in this checkout.
If you only changed a link declaration, [check its source and preview
just the links](configuration-basics.md#making-a-configuration-change).

Use `-s` (`--skip`) to exclude tasks instead. For example,
`dot -n -s packages` previews everything except the native package task.
AUR packages, other installers, and [overlay scripts](#dry-run-scope)
remain in scope. Review scripts first: previews can execute them.

### Include prerequisites

Selecting a task doesn't automatically select its prerequisites. If you
omit a required task, dotfiles warns and assumes it succeeded. To include
both required tasks and tasks that normally run first, inspect the
[expanded graph](../reference/task-reference.md#scheduling-model) before previewing:

```sh
dot graph up -o systemd --with-deps
dot -n -o systemd --with-deps
```

For systemd, expansion can add package installation, AUR setup, custom
recipe preparation, home links, and the launcher. For Git hooks, it can
add a repository sync. Exclusions apply last. Only updates and their
graphs accept `--with-deps`.

### Dry-run scope

A dry run (`-n` or `--dry-run`) doesn't apply the planned changes. It still
reads your machine and calls external tools. Review [overlay scripts](../reference/overlay-scripts.md#script-protocol)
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
[AI agents](ai-agents.md) for agent dependencies, and
[Visual Studio Code](visual-studio-code.md#extensions) and
[Vim and Neovim](vim-and-neovim.md#first-launch-and-plugins) for editor
extensions and plugins.

### Control what advances

Routine updates rarely need extra flags, but you can pin specific stages when
needed:

| Control | Effect and limit |
|---|---|
| `DOTFILES_SKIP_SELF_UPDATE=1` | Keeps the current CLI version; wrapper bootstrap can still download a missing binary |
| `--no-git-sync` | Skips Git sync for the checkout and overlay; the CLI release check still runs |
| `--only "$selectors"` | Runs only the named tasks without disabling startup checks; add `--with-deps` for prerequisites |
| `--skip apm` | Leaves agent deployments alone; settings fragments and the APM binary are separate |
| `--skip recipe-versions` | Keeps existing custom package pins; recipe preparation can still use them |

There is no single blanket offline switch.

### Unattended runs

In scripts or CI, specify the profile explicitly, disable interactive prompts,
and fail on skipped work if a complete run is required:

```sh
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

## Shell completions

Open a new Zsh or PowerShell session after installing completions. Pressing
Tab asks the current CLI which tasks apply to the checkout, profile, and
overlay on your command line. It won't prompt for or save a profile.

For managed shell startup files, prompts, and aliases beyond the CLI itself,
see [Shells](shells.md).

## Console output

Start with the header to check the run mode, platform, and active selections.
Upgrade and sync notices appear below it. Tasks print as they finish, not
necessarily in configuration order. Read the indented actions as well as the
status: one task can change many files or packages. When the details show
only some of the applied or planned actions, the task row includes the total.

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
Up · desktop profile · Arch Linux

CLI upgraded · v2026.01.01-1 → v2026.01.01-2
Repository synced · reloading configuration

Tasks · 17 unchanged · 3.4s
```

The reload notice accounts for the sync; the summary doesn't count it again.
The duration spans the whole invocation. An exit code of 0 can include skipped
work: use `--fail-on-skip` when completeness matters. If a task failed or was
blocked, [read the failed run](troubleshooting.md#read-the-failed-run) before
retrying. Earlier changes stay in place.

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

```sh
dot rm -n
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
and `dot rm` is not a relocation tool. The steps below assume an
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
   previously:

   <PlatformCommands>
   <template #linux>

   ```sh
   ./dotfiles.sh -n --no-git-sync -o launcher,symlinks,git-hooks,completions
   ```

   </template>
   <template #windows>

   ```powershell
   .\dotfiles.ps1 -n --no-git-sync -o launcher,symlinks,git-hooks,completions
   ```

   </template>
   </PlatformCommands>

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
   [verification checks](quickstart.md#5-verify-the-installation).

Keep the old sources and backups until the relocated links, launcher, and
affected applications are all working cleanly. Custom scripts and application
settings may still contain hardcoded absolute paths that this scoped update
does not rewrite.
