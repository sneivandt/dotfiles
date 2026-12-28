---
name: toml-configuration
description: >
  Use for TOML schemas, loaders, overlay merging, profile resolution,
  Config::validate, configuration validation, dotfiles check registration,
  and config drift tests. Prefer the owning domain skill for data-only edits
  and domain-specific check implementations. Overlay paths and scripts use
  overlay-scripts.
---

# TOML configuration and validation

Follow the [new-section checklist](../../../docs/content/development/contributing.md#config-backed-state).

## Loading and merging

- Reject unknown fields. Use `StringOrTable<T>` for mixed forms. Decode the
  parsed `ConfigDocument` to retain spans. The public inventory is required,
  while optional overlay files may be absent.
- Keep category conjunctions hyphen-separated and aligned with
  [profiles.rs](../../../cli/src/app/config/profiles.rs) and
  [preflight.rs](../../../cli/src/app/config/preflight.rs). Never silently
  default to base. Read-only resolution cannot prompt or persist.
- Reuse [OverlayEntry](../../../cli/src/app/config/merge.rs). Stamp source
  origin and append replacements after unmatched base entries. System file
  replacements keep their position so prerequisites precede activation.

## Validation

- Structural errors and conflicting target values can abort loading.
  Semantic warnings fail `dotfiles check` without blocking ordinary updates.
- Keep domain validators deterministic and read-only. Use `collect_views`
  to include inactive categories and both public and overlay sources.
  Validate individual items before deduplicating identical entries.
- [Validator](../../../cli/src/infra/config/validation.rs) predicates
  describe **invalid** conditions. A true result records a diagnostic.
- Check actual declarations and managed sources together in
  [config_drift.rs](../../../cli/tests/config_drift.rs).
