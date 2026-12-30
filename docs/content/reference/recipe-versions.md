---
title: Recipe versions
description: Refresh upstream release pins for managed Arch package recipes and keep release.json separate from generated PKGBUILD snapshots.
---

# Recipe versions

Before Paru can build a custom Arch package, its recipe needs a release
version and checksums for the downloads. This task reads the release
descriptors and refreshes those values. It doesn't install or upgrade software.

| Task detail | Value |
|---|---|
| Selector | `recipe-versions` |
| Commands | `up` |
| Availability | Arch/AUR support; work depends on managed recipes |
| [Requires success](task-reference.md#scheduling-model) | None |
| [Runs after](task-reference.md#scheduling-model) | [Packages](packages.md) |
| Implementation | [packages/arch_recipes/versions.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/domains/packages/arch_recipes/versions.rs) |

## What it does

Dotfiles looks up the stable upstream release for **every managed recipe**
in the main checkout, including software your profile doesn't install.
It stores the selected version and checksums in a generated `version.sh`.

A failed refresh is still a task failure. Existing pins may still produce a usable
snapshot, but they do not make the refresh itself successful. If selected,
[Package recipes](package-recipes.md) prepares those snapshots next, and
[AUR packages](aur-packages.md) installs missing packages.

## Configuration

Each directory under [packages/](https://github.com/sneivandt/dotfiles/tree/main/packages/)
needs a `PKGBUILD` and a `release.json` to participate. For example, the
[Codex descriptor](https://github.com/sneivandt/dotfiles/blob/main/packages/openai-codex/release.json)
identifies the upstream repository, tag prefix, and download for each
architecture. Edit the [descriptor](../development/custom-package-recipes.md#release-descriptor-schema)
to change release discovery, not the generated pins. To request installation,
add an [AUR package entry](aur-packages.md#configuration) separately.

## Preview and apply

Preview can query GitHub but doesn't write pins or release caches or run recipes:

```sh
dot -n -o recipe-versions
```

Each `update <recipe>` line identifies changed `version.sh` pins by recipe
directory name, such as `update openai-codex`. Preview and apply use the
same action wording, and `--verbose` adds the pin file paths. A release-query
failure is not proof that existing pins are current, so resolve any reported metadata,
authentication, or network problem before retrying. Once the diff looks right,
[apply the reviewed change](task-reference.md#preview-and-apply). Refreshing pins
alone does not prepare snapshots or install applications.

If you interrupt a refresh while it writes pins, completed updates stay in
place. The summary distinguishes them from files not yet attempted. Preview
again to see what remains.

## Removal

This task has no remove action. Removing a recipe does not uninstall packages previously
built from it; handle package removal separately from changes to release descriptors and
generated pins.
