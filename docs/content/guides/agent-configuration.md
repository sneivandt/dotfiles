---
title: Agent configuration
description: Separate Copilot and Codex preferences, reusable skills and plugins deployed through Agent Package Manager (APM), and repository instructions.
---

# Agent configuration

GitHub Copilot and OpenAI Codex read preferences from their own settings
files. You can change a model without reinstalling skills, or give an agent
instructions for one repository without changing anything in your home directory.

## Choose what to change

- **Model, permissions, memory, or UI:** Edit
  [conf/agent-settings.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/agent-settings.toml)
  and [preview the preference change](#agent-preferences).
- **A skill to use across projects:** [Add it to a local plugin](#add-a-skill-to-a-local-plugin)
  under [symlinks/apm/plugins/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/plugins/).
- **External package or Model Context Protocol (MCP) server:** [Declare the dependency](#add-a-package-or-configuration-fragment)
  in a [configuration fragment](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/config/).
  For private or employer-specific content, use the same layout in a
  [private overlay](private-overlays.md). Keep credentials out of both checkouts.
- **Instructions for one repository:** Edit its `AGENTS.md` or `.agents/skills/`.
  The agent reads them there; skip the deployment steps.

## Agent preferences

Edit [conf/agent-settings.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/agent-settings.toml)
to change the defaults for both profiles. For example, both tools use
`model` for model selection but have different keys for reasoning effort:

| Application | Reasoning effort | File dotfiles updates |
|---|---|---|
| Copilot | `effortLevel` | `~/.copilot/settings.json` |
| Codex | `model_reasoning_effort` | `$CODEX_HOME/config.toml`, normally `~/.codex/config.toml` |

Use the same `CODEX_HOME` when running dotfiles and Codex. A nonempty
override must be an absolute path and doesn't move the old file.
The desktop profile also connects Copilot CLI to the editor. Copilot
updates automatically on Windows but not on Linux.

Preview just the preferences. The verbose diff can include private values,
so review it locally:

```sh
dotfiles update --only agent-settings --dry-run --verbose
```

Check the destination and changed keys, then repeat without `--dry-run`
to apply. Dotfiles preserves undeclared keys and TOML comments. Removing
a declaration leaves the stored value in place. See [Agent settings](../reference/agent-settings.md)
for the format and how to override a single key on one machine.

### Copilot commit attribution

Both profiles turn off co-author attribution in Copilot CLI
(`includeCoAuthoredBy = false`). A separate [instruction file](https://github.com/sneivandt/dotfiles/blob/main/symlinks/copilot/copilot-instructions.md)
asks hosted sessions to omit it too. The preference task alone won't
install that file.

To preview both, run `dotfiles update --only agent-settings,symlinks --dry-run`.
This includes **all active links**. If `~/.copilot/copilot-instructions.md`
already exists, compare and back it up before moving it aside. Repeat the
preview before applying. Keep private guidance out of the linked file:
edits go directly into the public checkout.

## How the setup fits together

Your [profile and categories](profiles-and-categories.md) select both
preferences and packages. Dotfiles writes preferences directly to each
application. For packages, it combines the selected YAML files into
`~/.apm/apm.yml` and calls [Agent Package Manager](https://github.com/microsoft/apm)
(APM) to deploy them. Edit the source files rather than the generated
manifest, the lockfile, or the copies in each application.

A plugin can bundle skills (instructions with optional supporting files),
hooks, or other reusable content. MCP servers provide tools the agent can call.

```mermaid
flowchart TB
    accTitle: How reusable agent content reaches your tools
    accDescr: Selected YAML fragments merge into one manifest. APM deploys to its listed targets, then dotfiles handles detected desktop integrations. User preferences and repository instructions do not pass through APM.
    Frags["Selected fragments"] --> Manifest["Merged apm.yml"]
    Manifest --> Primary["APM deploys to listed targets"]
    Primary --> Extra["Detected integrations only"]
```

## What is in this setup

The [base fragment](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/config/base.yml)
selects two local plugins: [dot-skill](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/plugins/dot-skill/)
for deciding where customization belongs, and [dot-workflow](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/plugins/dot-workflow/)
for the ship and audit skills. You invoke these yourself. They aren't scheduled
Copilot App workflows. The [Arch fragment](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/config/arch.yml)
adds an external Arch Linux triage skill on Arch hosts.

## Deployment targets

Keep the base fragment's explicit targets. Without them, APM auto-detects any
harness directory present in your home directory and can deploy into tools you
did not intend to manage. The primary dotfiles deployment uses the targets in
the generated manifest:

| Manifest target | Destination |
|---|---|
| `agent-skills` | Shared skills in `~/.agents/skills`, read by Copilot CLI, the Copilot App, and other harnesses using the shared skills directory |
| `copilot` | MCP configuration in `~/.copilot/mcp-config.json` |

Beyond the primary manifest-driven deployment, dotfiles adds two integrations
when their host applications are detected:

- **GitHub Copilot App** (the desktop app): if `~/.copilot/data.db` exists, APM
  installs workflow packages and dotfiles enables them in autopilot.
- **Microsoft 365 Copilot Cowork** (experimental skills target): if a Cowork
  skills path is configured or detected, dotfiles copies selected shared skills
  into it without replacing Cowork's protected skill directories.

These are not ordinary entries in the base target list. Removing a manifest
target does not disable them. See [Detected integrations](#detected-integrations)
for their selection and cleanup rules.

## Add a skill or package

First choose the audience: repository-only guidance belongs in `.agents/skills/`,
reusable public content in a local plugin, and private content in an overlay.

### Add a skill to a local plugin

Use `example-tools` as a fictional plugin name in this walkthrough. Replace it
with a name that describes your reusable content; a plugin can contain one
skill or several related kinds of content.

Create the skill in the plugin's directory:
`symlinks/apm/plugins/example-tools/.apm/skills/change-summary/SKILL.md`:

```markdown title="symlinks/apm/plugins/example-tools/.apm/skills/change-summary/SKILL.md"
---
name: change-summary
description: Use when asked to summarize a code change for a reviewer.
---

Explain the user-visible change first, then the reason for it.
Separate remaining limitations from completed work.
```

For a new plugin, also create `symlinks/apm/plugins/example-tools/apm.yml`.
Use an [existing local package manifest](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/plugins/dot-skill/apm.yml)
as a template, changing its name and description for your content. Keep
`includes: auto` to discover skills and other content beneath `.apm/`.
Then add the plugin dependency as described below. Adding a skill to an
already-selected plugin needs no new dependency or symlink declaration.

Validate the package and preview deployment before applying it, as described
[below](#validate-preview-and-apply). Packing checks the package's structure;
it does not prove the instructions are useful or compatible with every target.

### Add a package or configuration fragment

This illustrative fragment selects the example plugin and the two base
deployment targets:

```yaml title="Example APM configuration fragment"
targets:
  - agent-skills
  - copilot

dependencies:
  apm:
    - ~/.apm/plugins/example-tools
```

For the walkthrough, add the dependency under `dependencies.apm` in the existing
[base.yml](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/config/base.yml);
preserve its other dependencies and explicit targets. This snippet shows the
shape of the configuration, not a replacement for that file.

The current base symlink declaration, `apm/plugins/*` in
[conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml),
already covers a new plugin directory here. Its installed link makes the
source available at `~/.apm/plugins/example-tools`. Apply new links before a
scoped deployment, following [Validate, preview, and apply](#validate-preview-and-apply).
A link makes a local plugin available; the manifest dependency selects it for
APM installation.

To add another package:

1. Add its dependency to the narrowest applicable fragment. Choose the
   dependency's version or revision rule deliberately; normal updates can
   fetch newer revisions when that rule allows them.
2. For a new local plugin, provide its `apm.yml` and content below `.apm/`.
   Use forward slashes in local dependency paths on both platforms.
3. If adding a fragment, declare its link in `conf/symlinks.toml`. Keep its
   category selection compatible with the local plugins it requires.
4. Confirm the package fits your [Deployment targets](#deployment-targets),
   then follow [Validate, preview, and apply](#validate-preview-and-apply).

Keep self-defined MCP servers as direct dependencies unless you intentionally
trust another package to declare them for you. Dependency-level `targets`
restrict a whole package. Split packages if their content needs different
destinations.

## Validate, preview, and apply

With a profile selected and APM available in your shell, check the local sources first:

```sh
dotfiles check --only diagnostics,symlink-sources,apm-plugins --fail-on-skip
```

The [APM plugins check](../reference/apm-plugins.md) packs local plugins
from **both the main checkout and the active overlay** in dry-run mode.
`--fail-on-skip` prevents a missing APM executable from looking like a pass.
This checks package structure, not which plugins the manifest will deploy.

If you added a local plugin, [preview and apply its link](../reference/symlinks.md#preview-and-apply)
before deploying. Review all selected links, not just the plugin. A normal
[first setup](getting-started.md) coordinates these tasks, but `--only apm`
doesn't install packages or create missing links.

Now preview the deployment:

```sh
dotfiles update --only apm --dry-run
```

### What a preview can show

A dry run requires APM on PATH. What it can show depends on whether the
generated manifest matches your source fragments:

- **Manifest matches:** dotfiles runs `apm update -g --dry-run` and summarizes
  APM's plan.
- **Manifest is missing or would change:** dotfiles describes the write and
  update/install commands. It cannot list individual removals from the new
  manifest without writing it first.

Neither path deploys content, writes the generated manifest, or changes the
Copilot App or Cowork integrations. APM's preview may contact upstream services.

### Apply the reviewed changes

::: warning Packages can do more than provide text
Review package sources and destinations before applying. Packages can contain
executable hooks, MCP servers, and scheduled workflows. When the Copilot App
is detected, dotfiles enables its managed workflows in **autopilot** mode.
:::

When you intend to deploy to your home, apply the reviewed changes:

```sh
dotfiles update --only apm
```

Dotfiles writes the merged manifest if needed, updates dependencies within
their version rules, then installs the result even if no revision advanced.
This deploys local skill edits too. It then applies the detected integrations.
For the example above, check for `~/.agents/skills/change-summary/SKILL.md`,
not just the source link under `~/.apm/plugins/`.
Upgrading the [APM executable](package-management.md#custom-arch-packages)
is separate from deploying content.

## Configuration fragments

The symlink configuration selects `.yml` and `.yaml` fragments for
`~/.apm/config/`. A filename such as `arch.yml` doesn't select a platform:
its symlink category does. Dotfiles reads selected sources directly, even
before you install their links.

Check the home directory too. Other YAML files there can add dependencies
and targets, including ordinary copies left by `dotfiles remove`. To take
a backup out of the merge, keep it **outside** `~/.apm/config/`.

Fragments merge in filename order rather than giving private overlays special
priority: `private.yml` sorts after `base.yml`, while `90-private.yml` sorts
before it. This differs from the
[TOML overlay merge](private-overlays.md#merge-rules). See
[Fragment merge rules](../reference/apm-packages.md#fragment-merge-rules)
for the exact key-by-key precedence table, duplicate handling, and the
unmanaged `~/.apm/apm.yml` safeguard.

## Detected integrations

Beyond the manifest targets, dotfiles manages two host-detected integrations
around APM:

- **Copilot App workflows:** When `~/.copilot/data.db` exists, dotfiles enables
  APM's experimental `copilot-app` support, installs workflow packages without
  forwarding manifest-wide MCP dependencies, and restores managed workflows to
  enabled autopilot state. Reopen the Copilot App if an updated schedule does
  not appear immediately, or close it and retry if it reports a database lock.

::: warning Disabling a managed workflow in the App is temporary
Dotfiles restores its managed workflows to **enabled, autopilot** state and
repairs their next-run schedules. The next agent-package update can enable a
workflow you disabled in the App. Change the package source or dependency
selection for a lasting change.
:::

- **Cowork skills:** When a Microsoft 365 Copilot Cowork skills directory is
  configured or detected, dotfiles copies selected skills from
  `~/.agents/skills` without overwriting Cowork's protected directories. Cowork
  is experimental and receives **skills only**, so targeted skills must work
  without MCP servers, hooks, prompts, agents, commands, or instructions.

See [Copilot App workflows](../reference/apm-packages.md#copilot-app-workflows)
and [Cowork skills](../reference/apm-packages.md#cowork-skills) for the
`cron_expression` grammar, SQLite repair rules, Cowork destination precedence,
symlink safety checks, and ownership inventory records.

## Removing packages and targets

Remove a dependency from its source fragment, then run the agent packages
task while a valid fragment remains. Native APM handles stale deployments;
Cowork uses the narrower inventory-based cleanup described above.

To remove a normal target, remove it from every contributing fragment because
target lists combine. The detected Copilot App and Cowork integrations are
controlled separately.

**Deleting the last fragment is not an uninstall.** With no managed or unmanaged
fragments, the task does not run. It leaves the generated manifest, lockfile,
and deployments alone. Keep a valid fragment while applying the intended empty
dependency set.

To remove all declared dependencies while retaining the base targets, keep a
selected fragment with:

```yaml
targets:
  - agent-skills
  - copilot

dependencies:
  apm: []
```

Remove dependencies from every other selected source and unmanaged home fragment
too, including `mcp`, `lsp`, and `devDependencies` groups. Lists combine, so an
empty list cannot clear another fragment's entries. Keep the retained fragment's
symlink declaration active.

Preview with `dotfiles update --only apm --dry-run`,
then remove `--dry-run` after reviewing the source changes and destinations.
When the manifest needs changing, preview describes delegated commands rather
than enumerating removals. Check the run log and affected targets before deleting
the retained fragment. See [preview behavior](#what-a-preview-can-show).

## Troubleshoot deployment

| Symptom | Next step |
|---|---|
| `apm` unavailable | Install it deliberately for the platform; a scoped agent task cannot bootstrap its own prerequisites |
| Authentication prerequisite unmet | Authenticate outside the run, for example with `gh auth login`, then retry |
| Unexpected dependency or target | Inspect effective fragment names and merge rules |
| Workflow repair warning | Check Python, App database access, and the managed prompt sources |
| Cowork path/copy failure | Check destination precedence, directory/link conflicts, and the ownership inventory |
| Package edits did not deploy | Confirm source links and inspect verbose native install output |

Inspect failures with `dotfiles log --id <run-id> --task apm --verbose`.
APM subprocesses cannot open interactive Git credential prompts: recognized
authentication errors are reported as unmet prerequisites, while other native
errors fail the task. Keep tokens out of fragments and diagnostic excerpts.

A failed run can already have changed the manifest or some targets without
rolling back. Fix the reported cause and rerun rather than deleting lockfiles,
whole deployment trees, or App data.
