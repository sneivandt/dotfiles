---
title: APM plugins
description: Validate local Agent Package Manager plugins with apm pack in dry-run mode without installing or deploying their content.
---

# APM plugins

This check asks Agent Package Manager (APM) to pack local plugins from the
main checkout and active overlay without deploying them. It checks package
structure, not whether an instruction is effective or a tool is safe.

| Task detail | Value |
|---|---|
| Selector | `apm-plugins` |
| Commands | `check` |
| Scope and tools | Main and overlay plugin directories; requires `apm` on `PATH` |
| Task dependencies | None; configuration loads before task selection |
| Implementation | [app/validation/checks.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/validation/checks.rs) |

## What it checks

In each checkout, dotfiles looks one level below
[symlinks/apm/plugins/](https://github.com/sneivandt/dotfiles/tree/main/symlinks/apm/plugins/).
It runs `apm pack --dry-run --verbose` in each directory containing `apm.yml`,
even if no selected fragment depends on that plugin. It doesn't check remote
packages or overlay scripts.

With APM installed, a missing plugins directory or a subdirectory without a
manifest contributes no packages. An unreadable directory or broken manifest
link fails the check. A pass with no plugins found doesn't confirm that your
new plugin was discovered.

See the [APM command reference](https://microsoft.github.io/apm/reference/) for
packaging details, [APM packages](apm-packages.md) for deployment behavior,
and [Validate, preview, and apply](../guides/agent-configuration.md#validate-preview-and-apply)
for the maintenance workflow (a clean pack check does not replace reviewing a
deployment preview).

## Run the check

```sh
dotfiles check --only apm-plugins --fail-on-skip --verbose
```

Check the verbose log for the expected plugin paths. `--fail-on-skip`
makes a missing `apm` executable an error. Fix the named source and rerun before
[previewing deployment](../guides/agent-configuration.md#validate-preview-and-apply).
