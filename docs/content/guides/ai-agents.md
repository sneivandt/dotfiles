---
title: AI agents
description: Set Copilot and Codex preferences, share skills and plugins across projects with Agent Package Manager (APM), or write instructions for one repository.
---

# AI agents

Use **preferences** to change how GitHub Copilot or OpenAI Codex behaves.
Use a **skill** to teach an agent a task, such as summarizing a change for
review. Where you put the instructions depends on who needs them.

| Goal | Where to start |
|---|---|
| Change my model, permissions, or editor settings | [Agent preferences](#agent-preferences) |
| Give instructions for one repository | Edit `AGENTS.md` or add a skill under `.agents/skills/` in that repository. No deployment needed. |
| Share skills across projects | [Add a skill to a local plugin](#add-a-skill-to-a-local-plugin) |
| Install a package or connect a Model Context Protocol (MCP) server | [Choose a configuration fragment](#configuration-fragments) |

Keep personal or employer-specific content in a [private overlay](private-overlays.md).
Keep credentials out of both checkouts.

## Agent preferences

If you're borrowing a preference, copy the setting, not the table header.
In [conf/agent-settings.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/agent-settings.toml),
`[base.copilot]` and `[base.codex]` tell dotfiles which tool to configure
for both profiles. In your own settings, `model` belongs in the top-level
JSON object for Copilot or above the first TOML table for Codex.

| Tool | Reasoning effort | File dotfiles updates |
|---|---|---|
| Copilot CLI | `effortLevel` | `~/.copilot/settings.json` |
| Codex | `model_reasoning_effort` | `~/.codex/config.toml` by default |

If you set `CODEX_HOME`, use the same absolute path for dotfiles and Codex.
Dotfiles writes `config.toml` there without moving the old file.

For ChatGPT desktop preferences, edit `[base.codex.desktop]`. For the GitHub
Copilot App, edit `[base.copilot-app]`, not the CLI table. Open the app once
to initialize its database, then close it before applying preferences.

::: warning Review permissions and retention before applying
The [Copilot App defaults](../reference/agent-settings.md#copilot-app-preferences)
allow unattended actions, skip confirmations and set both archive and deletion
timers to one day. The task also applies Codex permissions and memory settings.
:::

Preview **all declared preferences** locally because the file diffs can show
private values:

```sh
dot -n -o agent-settings -v
```

Check the file path and changed keys, then repeat without `-n` to apply.
This leaves skills and plugins alone. Dotfiles preserves undeclared keys
and TOML comments, so deleting a setting from the source won't reset it.
See [Agent settings](../reference/agent-settings.md) for per-machine overrides.

## What is in this setup

A plugin bundles related skills and supporting files. The
[base configuration](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/config/base.yml)
includes two local plugins:

- [dot-skill](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/plugins/dot-skill/)
  helps you decide where to put agent instructions.
- [dot-workflow](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/plugins/dot-workflow/)
  provides the ship and audit skills. You ask the agent to run them.
  They aren't scheduled Copilot App workflows.

On Arch Linux, the [Arch configuration](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/config/arch.yml)
also adds a troubleshooting skill.

### Deployment targets

Dotfiles combines the selected YAML files into `~/.apm/apm.yml`.
[Agent Package Manager](https://github.com/microsoft/apm) (APM) reads this
generated file to decide what to install and where. Keep the two explicit
targets in the base configuration. Without them, APM can detect and write
to other tools in your home directory.

| Target | What it installs |
|---|---|
| `agent-skills` | Skills in `~/.agents/skills/` for Copilot CLI, the Copilot App, and other tools that read this directory |
| `copilot` | MCP server settings in `~/.copilot/mcp-config.json` |

Dotfiles also checks for two desktop apps. Removing a target from the YAML
list doesn't turn off either integration.

- [Copilot App](../reference/apm-packages.md#copilot-app-workflows):
  If `~/.copilot/data.db` exists, dotfiles installs managed workflows and
  enables them in autopilot mode. To stop one permanently, change its source
  or remove its dependency. Disabling it in the app lasts only until the
  next deployment.
- [Microsoft 365 Copilot Cowork](../reference/apm-packages.md#cowork-skills):
  If you specify a Cowork skills directory or dotfiles detects one, it
  copies selected skills there. This experimental integration copies only
  skills, so they must work without hooks or MCP servers.

## Add a skill to a local plugin

This example creates a skill called `change-summary` in a new plugin called
`example-tools`. If you're adding a skill to a plugin that's already installed,
use that plugin's directory in step 1, then [validate and deploy](#validate-preview-and-apply).

### 1. Write the instructions

Create `symlinks/apm/plugins/example-tools/.apm/skills/change-summary/SKILL.md`.
The description tells the agent
when to use the skill. The body tells it what to do.

```markdown title="symlinks/apm/plugins/example-tools/.apm/skills/change-summary/SKILL.md"
---
name: change-summary
description: Use when asked to summarize a code change for a reviewer.
---

Explain the user-visible change first, then the reason for it.
Separate remaining limitations from completed work.
```

### 2. Describe the plugin

Copy [dot-skill's manifest](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/plugins/dot-skill/apm.yml)
to `symlinks/apm/plugins/example-tools/apm.yml`. Change the name to
`example-tools` and update the description. Keep `includes: auto` so APM
finds the skill under `.apm/`.

### 3. Select the plugin

In [base.yml](https://github.com/sneivandt/dotfiles/blob/main/symlinks/apm/config/base.yml),
append `~/.apm/plugins/example-tools` to the existing `dependencies.apm`
list. Use forward slashes even on Windows. This example shows just the new
entry and the targets. **Keep the other dependencies.**

```yaml title="Example APM configuration fragment"
targets:
  - agent-skills
  - copilot

dependencies:
  apm:
    - ~/.apm/plugins/example-tools
```

The `apm/plugins/*` rule in [conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml)
already covers the new directory. The link makes the plugin available to
APM. The dependency tells APM to install it.

## Validate, preview, and apply

With a [profile selected](profiles-and-categories.md) and APM on your PATH,
check the source files:

```sh
dot check -s config-files --fail-on-skip
```

The [APM plugins check](../reference/apm-plugins.md) tries packing local
plugins from both the checkout and the active overlay without installing
them. It checks package structure, not which plugins you've selected.
The command fails if a check has to skip, for example when APM is missing.

For a new plugin, [preview and apply its link](../reference/symlinks.md#preview-and-apply)
first. Review **all selected links**, not just the plugin. The commands
below don't create missing links or install APM.

### What a preview can show

```sh
dot -n -o apm
```

If the generated manifest matches your YAML files, dotfiles runs
`apm update -g --dry-run` and lists package additions, updates, and removals.
This can contact upstream services. If APM reports no changes and there are
no legacy Cowork records to clean up, the task counts as unchanged.

If the manifest is missing or needs to change, you'll see the planned write
instead. **The preview can't list individual removals in this case.** Review
the source changes and [destinations](#deployment-targets) before proceeding.

Neither preview writes the manifest or deploys content. Even after a quiet
preview, applying can still repair local deployments, sync Cowork skills,
or restore Copilot App workflow settings. These checks run during apply,
but the preview doesn't count them as changes.

### Apply and verify

::: warning Review every selected package, not just the skill you edited
This command can update dependencies within their version rules. Packages
can run hooks, provide MCP tools, or schedule workflows. Dotfiles enables
managed Copilot App workflows in autopilot mode.
:::

```sh
dot -o apm
```

Dotfiles writes the manifest if needed, updates dependencies, then installs
the packages even if no version changed. That last step picks up local edits.

### A skill passed validation but is missing

For the example above, follow the skill from source to installation. Stop
at the first mismatch:

1. Open `~/.apm/plugins/example-tools/.apm/skills/change-summary/SKILL.md`.
   If it's missing or shows the wrong instructions, check where the plugin
   link points before changing the package list.
1. In `~/.apm/apm.yml`, look for the plugin under `dependencies.apm` and
   `agent-skills` under `targets`. If either is missing, correct the
   [source fragments](#configuration-fragments), not the generated file.
1. Compare `~/.agents/skills/change-summary/SKILL.md` with the source.
   If the new instructions haven't arrived, [inspect the install log](#troubleshoot-deployment).
   If they match, check that the agent reads skills from that directory.

## Configuration fragments

A fragment is a YAML file that selects packages, MCP servers, or targets.
Edit the [source fragments](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/config/),
not the generated manifest, lockfile, or installed copies.

1. Choose the fragment that applies to the machines you want. For a new
   fragment, declare its link in [conf/symlinks.toml](https://github.com/sneivandt/dotfiles/blob/main/conf/symlinks.toml).
   The link's category selects the machines, not a filename like `arch.yml`.
1. Add the dependency and choose which versions to allow. Declare MCP
   servers directly unless you trust another package to choose them for you.
   A package's `targets` apply to everything in it.
1. [Validate, preview, and apply](#validate-preview-and-apply).

Dotfiles reads selected sources even before their links exist. It also
reads additional `.yml` and `.yaml` files in `~/.apm/config/`, including
copies left by `dot rm`. Store backups outside that directory.

Files merge in filename order. A private overlay doesn't automatically win:
`private.yml` sorts after `base.yml`, but `90-private.yml` sorts before it.
See [Fragment merge rules](../reference/apm-packages.md#fragment-merge-rules)
for duplicates and conflicts.

## Removing packages and targets

To remove one package or target, delete its entry from **every contributing
fragment**, including any extra files in `~/.apm/config/`. Lists combine,
so an empty list in one file won't clear another file's entries.

**Keep at least one fragment selected until cleanup finishes.** Deleting the
last fragment stops the task from running. It leaves the manifest, lockfile,
and installed content in place.

To remove all dependencies but keep the base targets, leave one selected
fragment like this and clear any remaining dependencies in other fragments,
including `mcp`, `lsp`, and `devDependencies`:

```yaml
targets:
  - agent-skills
  - copilot

dependencies:
  apm: []
```

[Preview and apply](#what-a-preview-can-show), then check the log and
destinations before removing the retained fragment. APM cleans up stale
deployments. [Cowork](../reference/apm-packages.md#cowork-skills) removes
only unchanged files that dotfiles recorded as its own.

## Troubleshoot deployment

Run `dot log -l` and set `run_id` to the failed run's ID. Inspect the
package task locally and keep credentials out of shared excerpts:

```sh
dot log --id "$run_id" --task apm -v
```

| Symptom | What to check |
|---|---|
| APM unavailable | Install APM and confirm it's on your PATH. |
| Authentication required | Sign in outside the run, for example with `gh auth login` for GitHub. APM can't prompt for Git credentials here. |
| Unexpected package or target | Check [configuration fragments](#configuration-fragments), including extra home files. |
| Skill missing or outdated | [Trace the skill from the plugin to the installed file](#a-skill-passed-validation-but-is-missing). |
| Copilot App workflow repair failed | Check Python and database access. If the database is locked, close the app and retry. |
| Cowork copy failed | Check the [destination and conflict rules](../reference/apm-packages.md#cowork-skills). Preserve local edits before moving a conflicting file aside. |

A failed run can leave some changes in place. Fix the reported cause and
[preview the retry](#what-a-preview-can-show) with `dot -n -o apm -v`
rather than deleting the lockfile, installed skills, or app data. Check
the [dependency graph](everyday-commands.md#include-prerequisites) before
expanding that selection.
