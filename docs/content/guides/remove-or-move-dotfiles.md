---
title: Remove or move dotfiles
description: Uninstall dotfiles integrations with dot rm, keep local copies of linked files, or repair paths after moving the checkout.
---

# Remove or move dotfiles

**Keep the checkout and overlay in place.** To uninstall dotfiles,
use `dot rm` to detach managed integrations. It leaves copies of your
current settings, not the files you had before setup. If you're
[moving the checkout](#move-a-checkout), skip removal entirely.

## Choose what to remove

- **One file:** [restore that file](manage-home-links.md#back-up-and-restore-a-file)
  rather than removing every home link.
- **All active home links:** preview `dot rm -n -o symlinks`. This keeps the
  launcher and Git hooks and doesn't select overlay scripts.
- **Desktop extras:** [return to base](profiles-and-categories.md#retire-desktop-configuration).
  Changing the profile alone won't detach links.
- **Everything dotfiles can detach:** [preview the full removal](#remove-dotfiles-from-a-machine).

## Remove dotfiles from a machine

Removal uses **today's declarations**, not an installation record.
Use the same profile and overlay you installed with. If your defaults
have changed, pass the original choices explicitly. Restore any missing
declarations or sources before proceeding.

::: warning Check scripts and timers first
A preview saves an explicit overlay path and can execute [overlay scripts](private-overlays.md#overlay-scripts).
Review them first. Packages, services, and [cleanup timers](security-and-trust.md#automatic-file-cleanup)
stay installed. Disable unwanted timers before removing the launcher.
:::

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
When the plan looks right, repeat the preview without `-n`, keeping any
task, profile, and overlay options.

### Verify the result

After full removal the launcher may be gone. From the checkout, use the
wrapper to read the latest non-preview removal log. The wrapper can
download a missing CLI.

<PlatformCommands>
<template #linux>

```sh
./dotfiles.sh log -c rm --mode apply
```

</template>
<template #windows>

```powershell
.\dotfiles.ps1 log -c rm --mode apply
```

</template>
</PlatformCommands>

Check the time and outcome against the run you just made. Inspect the
destinations you expected to detach: each former link should now be a
regular file or directory with the contents you wanted. Keep the sources
until removal succeeds and [no links still depend on them](troubleshooting.md#removal-leaves-settings-behind).

If you reinstall, those copies will block new links. Preserve your edits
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
   overlay moved too, [update its path](../reference/overlay-resolution.md#selection-and-persistence).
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
