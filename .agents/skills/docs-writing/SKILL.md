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
- Compare the title and description with the rendered outline. On a guide
  covering two tools, make both findable. Show what to edit or borrow,
  how to recognize success, and how to undo a trial where possible.
  Split distinct workflows, not long pages. Use the
  [audience criteria](../../../docs/content/development/writing-documentation.md#target-audiences)
  rather than imposing one template on guides, tasks, lookups, and runbooks.
- Apply the [code formatting test](../../../docs/content/development/writing-documentation.md#decide-what-needs-code-formatting)
  to every paragraph. Don't use backticks for emphasis: write “the desktop
  profile” in prose, `--profile desktop` where someone needs the syntax.
  Keep exact selectors in lookup tables and commands. Explain the outcome
  instead of repeating flags. Preserve warnings at the decision point.
- For application guides, verify which file to edit and when changes take effect.
  For task selection, dependencies, or removal, check the relevant update and
  removal graphs independently in [catalog.rs](../../../cli/src/app/catalog.rs).
  For validation membership, check [check.rs](../../../cli/src/app/commands/check.rs).
- For procedures, trace fresh, managed, and partial-failure states as applicable,
  including persisted preview choices, installed link conflicts, and copies
  left by removal.
- Preserve fence languages and title filenames parsed by
  [docs_contracts.rs](../../../cli/tests/docs_contracts.rs) and `documented_`
  tests for APM examples. Extend coverage for consequential new examples.
- Keep lookup headings at H2/H3 for the server-rendered outline and use
  distinct task descriptions for Pagefind. Select [checks](../../../docs/README.md#checks)
  by impact.
