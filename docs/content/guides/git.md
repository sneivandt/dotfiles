---
title: Git
description: Check your commit identity, borrow a Git alias, and review push URL rewrites, branch cleanup, and hook templates before adopting the shared config.
---

# Git

The [shared Git config](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/config)
contains my name and email, rebases on pull, and rewrites GitHub HTTPS push
URLs to SSH. A clone over HTTPS can therefore succeed even if you haven't
set up SSH for pushing. Review the [hook templates](#git-templates) and
[replace the identity](private-overlays.md#replace-an-application-file)
before adopting the file. If you only want a shortcut,
[try the alias for one command](#try-a-git-alias-without-installing-dotfiles)
without changing any of those defaults.

To check your configured identity, run these in the repository where
you intend to commit:

```sh
git config --show-origin --get user.name
git config --show-origin --get user.email
```

Check both the values and their source. The [Git config task](../reference/git-config.md)
writes individual global keys separately from the linked file. On Windows,
the desktop profile also [sets the editor](windows-and-wsl.md#git-editor).

## Use a different identity in one repository

If the shared identity is right for most projects, set an exception in the
clone that needs it. First check the origins above: if a value already comes
from `.git/config`, save it before replacing it. Set the shell variables
`commit_name` and `commit_email` to the name and address you want to publish:

```sh
git config --local user.name "$commit_name"
git config --local user.email "$commit_email"
git var GIT_AUTHOR_IDENT
git var GIT_COMMITTER_IDENT
```

The last two commands show the author and committer Git would use for a
new commit, without creating one. If they still show a different address,
check for `GIT_AUTHOR_EMAIL` or `GIT_COMMITTER_EMAIL` in your environment.
Changing the commit identity doesn't change which account pushes to GitHub.
It also doesn't change `github.user`. Review that separate setting if you
borrow the [push-protection hook](#git-templates): the hook exempts GitHub
repositories owned by that username.

## Check where a push would go

In a clone with a remote named `origin`, compare the fetch and push URLs
without contacting the server:

```sh
git remote get-url origin
git remote get-url --push origin
```

With the shared rewrite, `https://github.com/owner/repo.git` becomes
`git@github.com:owner/repo.git` for pushes only. An explicit push URL on
the remote takes precedence over `pushInsteadOf`. If you want to keep HTTPS
for both operations, leave the rewrite out when borrowing the config.

## Try a Git alias without installing dotfiles

To borrow a Git alias from the
[shortcuts file](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/aliases),
try it for one command in any repository:

```sh
git -c "alias.st=status --short --branch" st
```

The first line shows the branch, followed by any changes. Git forgets the
alias when the command finishes. To keep it, add `st = status --short --branch`
under `[alias]` in your own Git config after checking for an existing `st`.

| Shortcut | Purpose |
|---|---|
| `git st` | Show concise status and branch information |
| `git dis` | Review staged changes |
| `git lo` | Show a compact commit graph |
| `git gr "$pattern"` | Search tracked content for the given pattern |

With the full aliases file loaded, run `git alias` to see the complete list.
If you copy `git lo`, take the `compact` format from the `[pretty]` section too.

## Branch cleanup

Before running `git delete-merged`, inspect `git branch --merged HEAD`.
This lists local branches merged into the current commit, including some
the alias will protect. The alias calls a
[cleanup script](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/clean-merged-branches)
under `~/.config/git/templates/hooks.local/`, so copying the alias alone
isn't enough. The script uses Git's safe branch deletion, leaves tags alone,
and protects the default branch of origin (if known), main, master, dev,
develop, and any branch checked out in a worktree.

## Git templates

The shared Git config points `init.templateDir` at
[symlinks/config/git/templates/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/config/git/templates/).
Whenever you initialize or clone a repository, Git copies those hook
entrypoints while their helper scripts resolve from the managed directory at
runtime. These personal templates are separate from this repository's
[repository hooks](../development/contributing.md#git-hooks). Existing clones
only pick up new template entrypoints if you install them explicitly without
overwriting repository-specific hooks.

**The templates can automatically delete local branches.** After a merge or
rebase, [branch cleanup](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/clean-merged-branches)
uses `git branch -d` on branches merged into the default branch of origin,
not necessarily your current branch. It protects the same names and worktrees
as manual cleanup, including the current branch. It never changes remote
branches and silently skips cleanup after an amend or if `origin/HEAD` is absent.

Both cleanup methods stop before deleting anything if Git reports an error
reading the default branch or listing branches or worktrees.

The [push-protection hook](https://github.com/sneivandt/dotfiles/blob/main/symlinks/config/git/templates/hooks.local/pre-push)
guards main, master, develop, and the push remote's default branch. You
can protect extra branch names with repository-local `dotfiles.protectedBranch`
entries. GitHub remotes whose URL owner matches `github.user` (or fallback
`github.username`) are exempt based on that local name check rather than a live
GitHub permission lookup. When fetch and push URLs differ, the hook inspects
the push remote directly instead of trusting the fetch remote's cached default
branch, and it blocks the push if Git cannot read the destination or protection
settings.
