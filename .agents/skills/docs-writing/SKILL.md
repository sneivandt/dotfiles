---
name: docs-writing
description: >
  Use when drafting, auditing, polishing, or editing human-facing prose in
  README.md, docs/content/, or application READMEs: clarity, factual accuracy,
  examples, task reference pages, and page title/description/heading metadata.
  Not for VitePress navigation, Pagefind indexing/UI, rendering, or publishing
  alone (docs-publishing), or internal agent instructions (skill-maintenance).
---

# Documentation Writing

[Writing documentation](../../../docs/content/development/writing-documentation.md)
owns section audiences, owning-page routing, example/prose/metadata rules, and
acceptance scenarios. Use [docs-publishing](../docs-publishing/SKILL.md) for
site organization, VitePress navigation, Pagefind indexing/UI, rendering, or
publishing.

## Non-obvious repo invariants

- **No skill links in human docs:** Never link `.agents/skills/` from human
  documentation (`check-doc-site.py` enforces this).
- **Stable `README.md`:** Edit `README.md` only when a fact, managed-area
  entry, link, or `terminal-screenshot.svg` output drifts; omit personal
  migration history and exhaustive third-party GUI shortcut lists.
- **Task reference contracts:** Verify membership and edges in
  [app/catalog.rs](../../../cli/src/app/catalog.rs),
  [commands/check.rs](../../../cli/src/app/commands/check.rs), and
  [app/validation](../../../cli/src/app/validation/). Keep applicability vs
  runtime tools/privileges, blocking vs ordering-only/conditional edges,
  `--with-deps` expansion, separate `update` vs `remove` graphs, load errors vs
  post-load diagnostics, and dotfiles' supported subset explicit.
- **State-transition accuracy:** Verify procedures against code/tests across
  fresh, already-managed, and partial-failure states—including dry-run side
  effects (persisted profile/overlay selection, executing overlay scripts),
  exact-target declaration replacement vs installed-link replacement, and
  materialized copies left by `remove` that block re-linking.
- **Coupled contracts and SSR outline:** Preserve code-fence languages and
  `title` filenames parsed by
  [docs_contracts.rs](../../../cli/tests/docs_contracts.rs) and `documented_`
  APM YAML tests. Keep key lookup headings at H2/H3 so the SSR outline
  ([theme-startup.mts](../../../docs/.vitepress/theme-startup.mts)) includes
  them, and keep unique goal-oriented `description` frontmatter for Pagefind
  discovery.

## Verification

Reuse or extend [cli/tests/docs_contracts.rs](../../../cli/tests/docs_contracts.rs)
(and `documented_` tests for APM YAML or selector inventory) for new
consequential config examples or state transitions, and select checks from
[docs/README.md](../../../docs/README.md#checks). Walk
[acceptance scenarios](../../../docs/content/development/writing-documentation.md#acceptance-scenarios)
when changing authoring guidance.
