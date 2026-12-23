# Documentation site

This README is for maintaining the website at
[dotfiles.stuartneivandt.com](https://dotfiles.stuartneivandt.com/).
It stays in the repository, outside the published guide collection.
For writing or reorganizing guide content, start with
[Writing documentation](content/development/writing-documentation.md). Repository-wide coverage
selection lives in [Testing](content/development/testing.md); site-only checks are below.

## Preview locally

Use the [pinned Node version](.node-version) and native tools: Windows Node/npm for a
Windows checkout, Linux tools for a Linux checkout. Do not share `node_modules`
between them or run routine Windows site checks through WSL's `/mnt/c` mount.
Restore the locked dependencies with native `npm ci` after switching platforms.

The project [.npmrc](.npmrc) selects the public npm registry for documentation
dependencies, including `npm --prefix docs` commands and isolated committed
checks. It overrides user/global registry settings without changing other
projects. Command-line and environment registry overrides still take precedence.
The machine must be able to reach the registry over HTTPS; this setting does not
repair network or TLS failures.

From the repository root:

```sh
cd docs
npm ci
npm run dev
```

The development server uses `http://localhost:3000/` and fails if the port is
already in use. To inspect production rendering and the search index, stop the
development server, build first, then preview:

```sh
npm run build
npm run preview
```

Both manual previews use `http://localhost:3000/`. Run one at a time.
Browser tests use port 8000 separately.

The commands also work from PowerShell. Neither preview publishes the site or
applies machine configuration. For affected rendered behavior, inspect desktop
and narrow-screen navigation, search, theme choices, diagrams, and source links.

**For a local-only preview, use Python instead of `npm run preview`.**
The pinned VitePress preview server doesn't restrict listening to loopback
even with `--host`. Build as above, then serve only the public output from
the repository root:

```powershell
python -m http.server 3000 --bind localhost --directory docs/dist
```

Open `http://localhost:3000/` and stop the server with Ctrl+C when finished.
Use `python3` where required.

## Checks

Choose checks from the diff. Skills and ordinary prose usually need source
review and affected metadata/link checks, with no npm install, site build,
browser suite, or Rust compilation. Build when routes, rendering, generated
metadata, assets, or dependencies change; run focused browser tests for affected
layout, navigation, search, diagrams, or interaction. Use the full checker for
broad site changes or uncertain impact.

When running browser tests or the full checker, install the locked dependencies
above, then run this from `docs/` to install the browser runtime:

```sh
npx playwright install chromium
```

On a minimal Linux machine, Playwright may report missing system libraries.
Its `install --with-deps chromium` command can install those libraries, but that
is a host package change: use an authorized environment or a disposable runner.
CI adds `--only-shell` on its disposable Ubuntu runner. Both the desktop and
mobile projects use Chromium's headless shell, so CI does not need full Chrome.

To run the full native documentation checker from the repository root:

```powershell
python docs/check.py
```

Focused checks can also be the final local validation. Confirm their tested
inputs match the committed patch and reuse passing results until relevant
inputs change. Remote CI still runs its complete documentation job.

Choose the smallest check covering the edit. Commands below run from the
repository root unless the directory column says otherwise; use native tools
and `python3` where required. Node commands need the locked dependencies above.
For a focused browser check, set `test_title` to the title pattern to match.

| Edit | Directory | Focused command |
|---|---|---|
| Markdown links or destinations | Root | `python -B .github/workflows/scripts/check-doc-links.py .` |
| Skill metadata | Root | `python -B .agents/skills/skill-maintenance/scripts/check-skills.py .` |
| Skill validator or metadata convention | Root | `python -B .agents/skills/skill-maintenance/scripts/test-check-skills.py` |
| Link, frontmatter, or rendered metadata checker | Root | `python -B docs/tests/test_content.py` |
| Native check coordinator | Root | `node --test docs/tests/check.test.mjs` |
| TypeScript or Vue | `docs/` | `npm run check` |
| Markdown rendering or Node fixtures | `docs/` | `npm test` |
| Search indexing or metadata renderer | `docs/` | `node --test tests/search.test.mjs` |
| Configuration examples or JSON Lines contract | `cli/` | `cargo test --locked --profile ci --test docs_contracts` |
| APM YAML examples or selector inventory | `cli/` | `cargo test --locked --profile ci --lib documented_` |
| Keyboard, focus, contrast, or topic discovery | `docs/` | `npm run build` then `npm run test:browser -- --grep "keyboard|contrast|topic discovery|search puts"` |
| Other rendered behavior | `docs/` | `npm run build` then `npm run test:browser -- --grep "$test_title"` |

Rust commands use the pinned toolchain and isolated fixtures, not the live home
configuration. Unix-only path and symlink transitions run on native Linux;
Windows runs the portable decoder and JSON serialization cases. Review the
[documentation acceptance scenarios](content/development/writing-documentation.md#acceptance-scenarios)
when changing authoring guidance: metadata checks cannot prove its usefulness.

Use `python3` instead of `python` on systems that require it. The checker runs
skill metadata and its fixtures, source links, Vue/TypeScript diagnostics, Markdown and
checker fixtures, a production build, published links, and browser regressions.
It stops at the first failure. It does not install dependencies, run the Rust
compiler, or apply machine configuration.

For a full check of the committed snapshot, commit the patch, refresh the
comparison base with `git fetch origin`, then run:

```powershell
python docs/check.py --committed
```

This compares `origin/main..HEAD` and checks documentation from the committed
code in a temporary native checkout. It restores locked npm
dependencies there and runs the committed checker, ignoring staged, unstaged,
and untracked work. To compare against another Git ref, set `base_ref` to
that ref and use `--base "$base_ref"` with `--committed`.
This also works for mixed patches, but validates only their documentation.
It is optional when focused checks cover the affected behavior.
One successful platform is enough. For mixed patches, the coordinated
[implementation checker](content/development/pre-push-verification.md#implementation-and-mixed-patches)
can run documentation itself, once on the native platform, alongside the
selected implementation checks. If you already ran the committed docs checker,
set `docs_sha` to the commit SHA it printed and pass
`--docs-checked "$docs_sha"` to the broader
implementation checker
instead of repeating site checks in WSL.

If a local npm TLS failure prevents restoring the committed dependencies,
use the coordinator's
[explicit unavailable-coverage receipt](content/development/pre-push-verification.md#local-npm-tls-failures).
That records the gap without blocking a push or claiming documentation passed;
all other selected checks and the exact commit's CI documentation job remain required.

Rust example/serialization contracts, the task-selector fixture, and workflow
checks remain in CI. The Linux `docs` stage also runs the Rust documentation
contracts locally; the native site checker does not compile Rust. Changed
decoder or transition fixtures still need the implementation checks for their
applicable platforms.

The site checks required title/description frontmatter against rendered
metadata, navigation labels, filenames, published links, anchors, assets,
canonicals, the sitemap, and indexing metadata. Source checks resolve
current-repository GitHub `blob/main` and `tree/main` links locally, including
Markdown headings and source line ranges; unrelated external URLs are not
network-checked.
Browser regressions exercise the homepage, topic navigation,
search, theme persistence, warning callouts, and every Mermaid diagram at
desktop and mobile sizes. The site checker matches task outlines to rendered
headings. Browser tests check that tables, shell commands, and diagrams can
be read at a 375-pixel viewport without horizontal panning or shrinking
their text. Wrapped commands use a hanging indent. The copy button preserves
the original line breaks.
Keyboard regressions cover skip navigation, search dismissal and restored
focus; text and safety-callout contrast is checked in both themes.
Diagram labels must stay at least 14 CSS pixels.
Mobile emulation is not a native phone/browser test.

The browser suite starts and stops its own local preview on port 8000;
keep that port free.

## Find the owning source

The site uses VitePress's default theme. Dependencies are pinned in
[package.json](package.json) and its lockfile.

[theme-startup.mts](.vitepress/theme-startup.mts) makes the VitePress 1.6 header
layout and page outline available in the initial HTML, preventing a jump when
JavaScript starts. Heading collection matches the site's level-two/three outline.
The guarded transforms fail if upstream components change; review and remove
them when upgrading to a version that renders these values during SSR itself.

The custom search modal in [.vitepress/theme/PagefindSearch.vue](.vitepress/theme/PagefindSearch.vue)
traps focus while open and restores focus to the triggering element on Escape.
Keep the keyboard regression when updating the search component.

Vite and esbuild are direct, pinned development dependencies with npm overrides
so Dependabot can update them even while stable VitePress requires older
versions. Keep the overrides tied to those direct dependencies with `$vite`
and `$esbuild`; remove them when VitePress accepts patched versions itself.
The build targets Safari 14.1 or newer because patched esbuild cannot lower
destructuring for Safari 14.0. Other browser targets retain Vite 6 defaults.
Run `npm audit` after dependency changes and the full site checks before pushing.
CI audits the docs dependencies on docs changes and in the weekly dependency
security workflow. Dependabot groups security fixes separately from routine
version updates. Vite major updates stay on the tested Vite 6 line while stable
VitePress uses Rollup hooks that break with Vite 8's Rolldown bundler.
TypeScript major updates stay on hold while Vue's checker
requires the TypeScript 6 compiler API. Node type definitions stay on the major
version in `.node-version`. Revisit these restrictions when the related tools
change.

| Change | Source |
|---|---|
| Guide prose | [content/](content/) |
| Navigation, metadata, and build hooks | [.vitepress/config.mts](.vitepress/config.mts) |
| Pagefind search indexing | [.vitepress/search-index.mts](.vitepress/search-index.mts) |
| Search trigger and modal UI | [.vitepress/theme/PagefindSearch.vue](.vitepress/theme/PagefindSearch.vue) |
| Theme registration | [.vitepress/theme/index.ts](.vitepress/theme/index.ts) |
| Diagram rendering | [.vitepress/theme/MermaidDiagram.vue](.vitepress/theme/MermaidDiagram.vue) |
| Brand accent, wordmarks, wrapping page outlines, and diagram containment | [.vitepress/theme/style.css](.vitepress/theme/style.css) |
| Linked Linux and Windows command tabs | [.vitepress/theme/PlatformCommands.vue](.vitepress/theme/PlatformCommands.vue) |
| Hero heading wordmark mask | [.vitepress/theme/wordmark.svg](.vitepress/theme/wordmark.svg) |
| Domain and static assets | [public/](public/) |

VitePress reads only `content/` and copies assets from `public/`. Guides and
Development live in `content/guides/` and `content/development/`. Tasks and
CLI reference share `content/reference/`; the Tasks sidebar determines which
pages get the Tasks search filter. The unlisted `404.md` stays at the content root.
Keep filenames unique across sections. VitePress rewrites the source paths to
flat extensionless URLs (`cleanUrls: true`), with the introduction at `/`.
Three pages keep their original filenames and URLs: **Commands and flags**
(`/cli-reference`), **Configuration** (`/configuration-files-and-paths`),
and **Task catalog** (`/task-reference`).
Pages keep one Markdown H1 and source-relative `.md` links, including
`../reference/` or `../guides/` when crossing sections. The Markdown renderer
maps those cross-section links to the flat public routes. Edit links use the
original source path. Heading slugs use the same GitHub-compatible algorithm as
the repository link checker.

## Navigation and appearance

Edit the sidebars in [.vitepress/config.mts](.vitepress/config.mts). Each
section has its own previous/next sequence:

- **Guides** starts with setup, trust, and everyday commands, followed by
  customization. Keep the next three groups in sync with the homepage:
  Platforms and packages, Terminal and Git, and Editors and AI. Recovery comes last.
- **Tasks** opens the task catalog, followed by six groups of task pages.
  Group related tasks by domain and put prerequisites before the tasks that
  use them, not in alphabetical order.
- **CLI reference** groups lookups by running the CLI and inspecting results.
  Link each lookup from the question index on Commands and flags.
- **Development** covers design, implementation, testing, and delivery.

Keep existing task URLs flat: the grouping is navigation, not a second set of routes.
Page boundaries follow reader tasks rather than length.
The active header link follows the page, including direct links from another
section and search results. Search covers all four sections.

Local search is powered by Pagefind, built in VitePress's `buildEnd` hook via
[.vitepress/search-index.mts](.vitepress/search-index.mts) into `dist/pagefind/`
and served through [.vitepress/theme/PagefindSearch.vue](.vitepress/theme/PagefindSearch.vue).
Indexing prepares cleaned in-memory HTML copies of each page (leaving published
HTML unchanged), injects each page's escaped frontmatter description once in its
introduction, tags section filters (`Guides`, `Tasks`, `CLI reference`, `Development`),
weights reader guides above development docs, and respects the `search: false`
opt-out (including `404.md`). Section headings and body content remain in the
index, and results group by page with highlighted excerpts and heading anchors.
Search keeps command words such as `why` in `dot why`, but drops them
from ordinary questions. Descriptions naming the exact command take
priority over prefix matches such as “Login shell” for `dot log`.
CLI reference tables with a flag in the first column supply the definitions
used for queries such as `--only`. Results load in batches of 12 pages.
**Show more results** moves focus to the first newly loaded page.
Frontmatter descriptions also feed HTML and Open Graph summaries; title,
canonical, sitemap, and robots metadata continue to identify the public page.
Write metadata using
[Help readers find the topic](content/development/writing-documentation.md#help-readers-find-the-topic),
and test representative reader queries rather than adding keyword meta tags.

The site title returns to the landing page at `/`, which is omitted from the
Guides sidebar. The landing page uses VitePress's native `home` layout with a
hero logo, personal introduction, setup notes, app directory, and footer aligned
to a shared column width. Keep the three actions on one row and the first
app link visible without scrolling at 375 × 667.
The Guides header link opens Quickstart, which owns
the setup walkthrough. Use `<PlatformCommands>` with `<template #linux>` and
`<template #windows>` for two ways to run the same command. The tabs share
the reader's last choice across pages and save it in browser storage for
later visits. Linux is the default. Keep warnings outside the tabs and
commands in Markdown fences so both platforms remain searchable.
Guides have a heading outline through
level three, source edit links, and previous/next navigation within the current
section.

Inline code uses a monospace font in the surrounding text color, without a
background or padding. Keep that rule separate from fenced examples and
preserve the background of safety warnings. The home page lists guide links
by app name without cards or descriptions.

The site uses VitePress's default theme with Tokyo Night accents in
[.vitepress/theme/style.css](.vitepress/theme/style.css), the hero heading
wordmark mask in [.vitepress/theme/wordmark.svg](.vitepress/theme/wordmark.svg),
and a [transparent logo](public/assets/logo.svg) shared by the header and root
README. Keep `prefers-color-scheme` inside the SVG so it follows the embedding
page's color scheme even when the browser prefers the opposite theme. The blue
wordmark is the fallback for renderers without media queries. New site visits default
to dark mode; the native theme switch retains a reader's light/dark choice.
VitePress also supports following the system preference through its saved `auto`
setting.

Safety callouts use `::: warning Title` blocks. Mermaid is loaded locally on
pages containing diagrams and rerenders when the theme changes, including
during client-side navigation. Give diagrams an `accTitle` and `accDescr`,
use short labels, and keep rendered text at least 14 CSS pixels tall.
Check both themes at 375px wide. Let table cells wrap, shorten labels, or
split wide tables rather than shrinking the text or relying on horizontal
scrolling.

## Configure publishing

In **Settings > Pages > Build and deployment**, select **GitHub Actions** as
the publishing source, not **Deploy from a branch**. This is a repository
setting; editing site files does not change it.

VitePress derives its site URL from
[public/CNAME](public/CNAME),
which is also copied into the build. Keep the custom domain and HTTPS
enforcement configured in Pages. CNAME does not configure DNS or enable HTTPS.

When changing the domain, update these together:

- `public/CNAME`, which contains the hostname, not a full URL.
- The canonical, social, and structured-data URLs generated by
  [.vitepress/config.mts](.vitepress/config.mts).
- The sitemap URL in
  [public/robots.txt](public/robots.txt)
  and the published-site links in the root README.
- Domain-specific expectations in the
  [browser tests](tests/browser/responsive.spec.ts).

The current site assumes a domain root. Publishing a fork under a Pages project
path such as `/dotfiles/` needs a VitePress base-path configuration and a review of
root-relative links and assets; changing CNAME alone is not enough. Forks need
their own Pages and Actions setup. Publication accepts only a successful push
CI run on `main` from the same repository, not a pull-request run or a run
from another repository.

Only the landing page (`/`) is indexed (`index, follow, max-image-preview:large`)
and included in the sitemap. Guide, reference, and development pages emit
`noindex, follow` so search engines prioritize `/` while still discovering
links back to it and keeping rich social previews and local search; `404` emits
`noindex, nofollow`. Keep `robots.txt` allowing `/` so crawlers can read each
page's robots metadata.

Documentation checks participate in `ci-success`, including on docs-only
changes. Repository links and skill metadata are checked on every push. Site
builds and browser tests run when `docs/` or site tooling changes; Rust
example contracts run when CLI inputs or published guides change. Full CI
requests select all three checks.

The site job uploads the verified static site for a push to `main`. Pushes also
compare site inputs against the last successful Pages deployment, so a failed
or superseded publication is retried even by a later code-only push. An
unavailable deployment baseline selects a build. When no site build is selected,
publication skips the artifact download and deployment.
The [publishing workflow](../.github/workflows/pages.yml) downloads that exact
CI run's artifact after the aggregate succeeds, rather than rebuilding it.
A completed build that no longer matches `main` is skipped rather than rolling
the site backward.

If `package` succeeded but `deploy` failed and the commit is still current
on `main`, choose **Re-run failed jobs** in the publishing run. This reuses
the uploaded Pages artifact. If it has expired, choose **Re-run all jobs**
to package the verified CI site again while the `docs-site` artifact is available.

Before pushing, use the [committed-patch checker](content/development/pre-push-verification.md).
After pushing, follow CI and **Publish documentation** for the exact commit.

## Diagnose publishing and indexing

| Symptom | Check |
|---|---|
| A push did not publish | The exact commit's CI and publication results; PR, cross-repository, and superseded runs do not deploy |
| The site shows old content | The deployed commit and successful Pages deployment, not only a local build |
| The custom domain fails | Pages domain settings, DNS, and HTTPS; CNAME alone is insufficient |
| The landing page is not indexable | The deployed page's robots metadata and response headers, then its canonical URL and sitemap entry |
| Links or callouts render incorrectly | Compare the Markdown source and renderer settings in `.vitepress/config.mts` with `dist/` after `npm run build` |

Allowing crawlers in `robots.txt` does not override a `noindex` directive.
Correct the deployed metadata before requesting another crawl. Verify the
public pages, HTTPS, and HTTP-to-HTTPS redirect separately; a successful upload
does not prove that readers can reach the site.
