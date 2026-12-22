---
title: Everyday commands
description: Preview and apply changes with dot up, inspect a failed run with dot log, move a checkout, or remove dotfiles while keeping local copies.
---

# Everyday commands

**Running `dot` alone applies an update.** Start with a preview instead.
[Review overlay scripts](#dry-run-scope) first: even previews can execute them.

| Goal | Start here |
|---|---|
| [Preview an update](#update) | `dot up -n` |
| [Read the latest run](#logs) | `dot log` |
| [Investigate a failure](#find-a-failed-update) | `dot log -l` |
| [Find the file to edit](#inspect-a-managed-path) | `dot why .config/git/config` |
| [Validate the checkout](#check-configuration) | `dot check` |
| [Preview just the home links](#select-tasks) | `dot -n -o symlinks` |
| [Preview removal](#remove-integrations) | `dot rm -n` |

These examples assume you've [installed the launcher](quickstart.md#5-verify-the-installation).
If you've moved the checkout, [repair the launcher and links](#move-a-checkout)
before using it.

## Update

A normal update can pull new commits and apply settings that weren't in
the preview. To stay on the checkout and overlay you reviewed, skip Git
sync for **both** preview and apply. This doesn't prevent
[CLI self-update](#control-what-advances) or package downloads.

| Settings to use | Preview | Apply |
|---|---|---|
| After sync | `dot up -n` | `dot up` |
| Without sync | `dot up -n --no-git-sync` | `dot up --no-git-sync` |

Check the profile and overlay in the preview header. Review planned changes,
skips, and failures. On Arch, installing one missing package can upgrade
the system.

Remove only `-n` to apply. Keep any [task filters](#select-tasks) or
other options you used. Read the [summary](#console-output) even on success.

## Logs

**A preview gets its own log.** If you've run a check or another preview
since the update, find the run you want by time and outcome. Reading logs
doesn't create a new one.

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
dot list
dot list --all
dot graph up
```

The second command includes inactive tasks. The graph shows which tasks
wait for others. Neither view checks installed tools or predicts changes.
A listed task can still skip if a tool is missing. With an existing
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
**Source** is the file dotfiles wants to link, not necessarily the one
your app reads today. Check **Up** before editing.

| Up says | What to do |
|---|---|
| `already linked` | Edit the source. If Git ignores a setting, [check which value wins](../reference/git-config.md#check-which-value-wins). |
| `create managed link` | [Preview the Symlinks task](#select-tasks) to see every link it would create. |
| `blocked` | Read the reason. For an occupied destination, [back it up](quickstart.md#back-up-and-restore-a-file) before moving it aside. Repeat the lookup. |

An inactive declaration belongs to another profile or platform. For a
file inside a linked directory, try `dot why .config/nvim/init.vim` on
Linux. **Requested source** identifies the individual file. **Target**
identifies the whole directory link that update and removal act on.
On Linux you can also inspect a system file with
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
Updating · desktop profile · Arch Linux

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

`dot rm` detaches integrations. It doesn't uninstall software
or restore the files you had before setup. Choose the scope first:

- **One file:** [restore that file](quickstart.md#back-up-and-restore-a-file)
  rather than removing every home link.
- **All active home links:** preview `dot rm -n -o symlinks`. This keeps the
  launcher and Git hooks and doesn't select overlay scripts.
- **All removable integrations:** [preview the full removal](#remove-dotfiles-from-a-machine).
- **Moving the checkout:** [repair paths](#move-a-checkout) instead.

### Remove dotfiles from a machine

Keep the checkout, overlay, and declarations intact. Use the same profile
and overlay you installed with. If your defaults have changed, pass the
original choices explicitly. A preview saves an explicit overlay path and
can execute [overlay scripts](private-overlays.md#overlay-scripts), so
read them first.

```sh
dot rm -n
```

| Removed integration | Result |
|---|---|
| Managed home links | Replaced with standalone copies of the current source files |
| Managed Git hooks and launcher | Deleted only if they still match their managed contents |
| Active overlay scripts | Run their removal action if the script's check finds managed state |

Check each `copy <home path> from <source>` line. Ordinary files and
unrelated links stay untouched. Missing destinations stay empty unless
you request [copies at missing paths](../reference/symlinks.md#removal)
with `--copy-missing`.

Review [what stays installed](../reference/task-reference.md#remove-tasks).
In particular, services and [cleanup timers](security-and-trust.md#automatic-file-cleanup)
can keep running. Disable unwanted units before removing the launcher.

When the plan looks right, repeat the preview without `-n`. After a full
removal, the launcher may be gone. To read the log, run `./dotfiles.sh log`
or `.\dotfiles.ps1 log` from the checkout.

Keep the sources until removal succeeds and no links point into them.
If you reinstall, the copies will block new links. Preserve your edits
and move aside only the copies you intend to replace.

## Move a checkout

Moving the checkout leaves the launcher and home links pointing to the
old location. Use the wrapper in the new checkout to repair them.
Don't run removal first.

1. **Before moving**, wait for dotfiles commands to finish. Save work in
   affected apps, back up local edits, and note your profile and overlay.
   Use your usual file tools for a normal clone or `git worktree move`
   for a linked worktree.
2. **In the new checkout**, correct `DOTFILES_ROOT` if set. If the
   overlay moved too, [update its path](private-overlays.md#selection-and-persistence).
3. **Preview the repair** with your original profile and overlay:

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

4. **Resolve conflicts.** [Inspect each old target](private-overlays.md#switch-an-installed-link).
   Move only the obsolete link or junction aside, never the directory it
   points to. Preserve unrelated files and modified hooks or launchers.
5. **Preview again.** When the new paths are correct and conflicts are
   resolved, repeat without `-n`. For source builds, keep `--build` right
   after the wrapper name. Open a new shell and
   [verify the installation](quickstart.md#5-verify-the-installation).

Keep the old sources and backups until the relocated links, launcher, and
affected applications are all working cleanly. Custom scripts and application
settings may still contain hardcoded absolute paths that this scoped update
does not rewrite.
