---
name: docs-publishing
description: >
  Use for adding or moving docs pages, VitePress navigation, Pagefind indexing
  or UI, theme, assets, domain changes, site checks, and Pages publication.
  Prose and frontmatter alone use docs-writing.
---

# Documentation publishing

[Site maintenance](../../../docs/README.md) owns routes, indexing policy,
navigation, and [checks](../../../docs/README.md#checks).

- Keep filenames unique across sections and public routes flat. Update
  incoming links and [navigation](../../../docs/.vitepress/config.mts)
  on moves without adding redirects. Preserve task grouping and dependency order.
- Keep [homepage topics and sidebar groups](../../../docs/README.md#navigation-and-appearance)
  in sync. Section renames also affect Pagefind metadata, weights, filters,
  and browser assertions. Follow a reader question from the homepage,
  sidebar, and search to the answer. Test natural language alongside exact
  titles, moved heading anchors, and selectors.
- Check both themes and 375px width. Keep all three hero actions on one row.
  Fit content by shortening labels or reorganizing it. Keep Mermaid text at
  least 14 CSS px with accessible titles and descriptions.
- Keep inline literals unboxed in prose, tables, and warnings. Check that
  theme overrides leave fenced examples and warning surfaces distinct. For
  dense prose, use [the writing guide](../../../docs/content/development/writing-documentation.md#decide-what-needs-code-formatting)
  rather than hiding code formatting with CSS.
- Check [terminal-screenshot.svg](../../../docs/public/assets/terminal-screenshot.svg)
  against CLI output and [browser assertions](../../../docs/tests/browser/site.spec.ts).
- Domain changes couple CNAME, canonical and social metadata, structured data,
  robots, sitemap, README links, and browser tests. Verify HTTP and HTTPS
  redirects separately. Site edits alone never authorize account or DNS changes.

Follow [CI monitoring](../ci-cd-patterns/SKILL.md#after-pushing) for deployment.
