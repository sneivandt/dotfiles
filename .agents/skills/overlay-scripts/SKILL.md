---
name: overlay-scripts
description: >
  Use for private overlay path selection, script execution, and dynamic
  OverlayScriptTask discovery. TOML section merging belongs to toml-configuration.
---

# Overlay scripts

- Keep [resolution](../../../cli/src/domains/overlay/resolution.rs) read-only.
  Explicit linked worktrees require interactive confirmation. Only the
  [runner](../../../cli/src/app/commands/runner.rs) persists explicit selections.
- Enforce canonical containment for [script paths](../../../cli/src/domains/overlay/resources/script.rs),
  including symlink escapes.
- Both previews execute private code. Update runs `--check` and invokes
  `--dryrun` only when work is needed. Removal runs `--check` or the opted-in
  `--check-remove`, then reports planned cleanup without invoking `--dryrun`
  or `--remove`. See the [exit codes](../../../docs/content/reference/overlay-scripts.md#script-protocol).
- Build [dynamic tasks](../../../cli/src/domains/overlay/scripts.rs) from the
  immutable snapshot in configuration order. Preserve stable
  `script-<normalized-name>` selectors and rebuild only at the repository
  reload boundary.
