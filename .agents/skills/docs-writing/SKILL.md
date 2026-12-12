---
name: docs-writing
description: >
  Use for human-facing README and docs prose, task references, examples,
  headings, and frontmatter. Use docs-publishing for site changes and
  skill-maintenance for agent instructions.
---

# Documentation writing

Follow [Writing documentation](../../../docs/content/development/writing-documentation.md)
for page ownership, authoring rules, and acceptance scenarios.

- Keep skill links out of human docs. Limit routine README edits to facts,
  managed areas, links, and terminal illustration drift.
- Verify update and removal graphs independently in
  [catalog.rs](../../../cli/src/app/catalog.rs). Check validation membership in
  [check.rs](../../../cli/src/app/commands/check.rs). Trace fresh, managed,
  and partial-failure states, including persisted preview choices, installed
  link conflicts, and copies left by removal.
- Preserve fence languages and title filenames parsed by
  [docs_contracts.rs](../../../cli/tests/docs_contracts.rs) and `documented_`
  tests for APM examples. Extend coverage for consequential new examples.
- Keep lookup headings at H2/H3 for the server-rendered outline and use
  distinct task descriptions for Pagefind. Select [checks](../../../docs/README.md#checks)
  by impact.
