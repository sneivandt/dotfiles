---
name: docs-publishing
description: >
  Use for documentation organization and site management: adding or moving
  docs/content/ pages, README/site links, VitePress navigation, themes,
  search, diagrams/assets, domain configuration, site checks, or Pages
  publishing. Not for prose-only editing (docs-writing), internal agent
  instructions (skill-maintenance), or CLI binary releases (ci-cd-patterns).
---

# Documentation Management and Publishing

[docs/README.md](../../../docs/README.md) owns preview, checks, and site
architecture; [config.mts](../../../docs/.vitepress/config.mts) owns the
navigation inventory; [Writing documentation](../../../docs/content/development/writing-documentation.md)
and [docs-writing](../docs-writing/SKILL.md) own topic ownership and prose.

## Coupled site contracts

- **Pages, routes, & search**: Keep guide URLs flat with matching title,
  filename, and route; update incoming links on moves and never add
  rename-compatibility routes. Keep only `/` indexable (`index, follow`) and in
  the sitemap, inner pages `noindex, follow`, and the `404` page excluded
  (`search: false`, `noindex, nofollow`). Place new pages by section audience
  ([docs-writing](../docs-writing/SKILL.md#section-audiences)): curious
  external visitors in `guides/`, lookup contracts in `reference/`, and
  maintainer/agent runbooks in `development/`. Keep Guides grouped into
  `Start here`, `Managed areas`, `Platforms`, and `Safety and recovery`, keep
  Reference task pages 1:1 per built-in task grouped by domain in dependency
  order rather than one flat alphabetical list, and keep Development grouped
  into `Overview`, `Implementation`, `Testing and debugging`, and
  `Verification and releases`. When polishing metadata,
  headings, or navigation, verify Pagefind with natural-language queries
  alongside exact titles and selectors.
- **Theme, layout, & assets**: Prefer native VitePress controls and theme
  persistence, and inspect rendered pages in both dark and light themes
  (including text and safety-callout contrast). Verify *content* fits at 375px
  phone width without horizontal panning or shrinking text (shorten labels or
  reorganize rather than shrinking text, including keeping the 3 hero action
  buttons on `/` on one row). Keep Mermaid diagrams top-to-bottom
  with short labels (at least 14 CSS px), accessible titles/descriptions, and
  nearby prose takeaways. Keep `docs/public/assets/` (including
  `terminal-screenshot.svg`) aligned with current CLI output and
  `docs/tests/browser/site.spec.ts`.
- **Domain & publication**: Keep `CNAME`, canonical/OG/structured metadata,
  `robots.txt`, sitemap, `README.md` URLs, and browser assertions aligned.
  Pages must deploy the same-run verified CI artifact from a successful push on
  `main`, reject superseded runs, and never execute a checkout with deployment
  credentials. Verify HTTPS and HTTP redirects separately for domain changes.

## Checks

Select affected checks from [docs/README.md](../../../docs/README.md#checks).
Never share `docs/node_modules` across Linux and Windows. For publication
monitoring, follow [ci-cd-patterns](../ci-cd-patterns/SKILL.md#after-pushing).
Site edits do not authorize DNS, account, or Pages settings changes.
