---
title: Writing documentation
description: Choose a guide's scope, verify procedures and examples, write searchable page metadata, and maintain task references for human readers.
---

# Writing documentation

Answer the question in the title before introducing an example. A reader on
[Shells](../guides/shells.md) might want to change a prompt, an alias, or
Tab completion. Help them find the relevant file before walking through
how to check a particular alias. On a page
about a single task, lead with what it changes and what it leaves alone.

For previews of the site itself, build checks, and publication, use the
[site maintenance README](https://github.com/sneivandt/dotfiles/blob/main/docs/README.md).

## Target audiences

Each documentation section serves a distinct primary reader, which shapes its
opening, level of context, and tone:

- **Guides:** A curious external reader exploring this personal setup,
  borrowing ideas or configuration, or cautiously trying or forking it
  (future-self is secondary). Open with what the area covers and why it is
  arranged that way, link real tracked files to inspect or borrow, explain
  concepts before repo-specific mechanics, keep safety and backup guidance
  beside runnable commands, and omit historical migration notes for old
  personal checkouts.
- **Tasks:** Anyone deciding which task to select or what it will change.
  Document the selector, prerequisites, configuration, conflicts, and
  removal rules for that task.
- **CLI reference:** Anyone operating, scripting, or inspecting the CLI.
  Give exact syntax, precedence, output schemas, and exit codes without
  a tutorial preamble or personal narration.
- **Development:** Repository maintainers (the author returning later and
  coding agents). Write concise engineering runbooks covering architecture,
  invariants, change checklists, isolated testing, debugging, and CI or release
  mechanics rather than generic open-source onboarding.

## Choose the owning page

Start from the reader's question rather than the codebase layout. Update an
existing guide when the workflow is the same, and split out a new page only for
a distinct workflow or audience, not just because a page is getting long.

| Reader's question | Owning page |
|---|---|
| How do I install this checkout? | [Quickstart](../guides/quickstart.md) |
| What should I run day to day? | [Everyday commands](../guides/everyday-commands.md) |
| How do I add my first home link? | [Add a home link](../guides/manage-home-links.md#add-a-home-link) |
| How do I uninstall or relocate the checkout? | [Remove or move dotfiles](../guides/remove-or-move-dotfiles.md) |
| Why didn't the CLI start? | [Startup problems](../guides/startup-problems.md) |
| How do I recover from a failed run? | [Troubleshooting](../guides/troubleshooting.md) |
| Which application file should I edit or borrow from? | The relevant Developer tools guide, such as [Shells](../guides/shells.md) or [Visual Studio Code](../guides/visual-studio-code.md) |
| What is the exact command or flag? | [Commands and flags](../reference/cli-reference.md) |
| What does an update advance or removal leave behind? | [Updates and removal](../reference/updates-and-removal.md) |
| Which tasks are included, and what do graph labels mean? | [Task selection](../reference/task-selection.md) and [Task discovery](../reference/task-discovery.md) |
| What can a preview change? | [Previews and side effects](../reference/previews-and-side-effects.md) |
| When do prompts, strict skips and locks apply? | [Automation and concurrency](../reference/automation-and-concurrency.md) |
| What do task symbols and totals mean? | [Console output](../reference/console-output.md) |
| Where are logs stored and how can I filter them? | [Run logs](../reference/run-logs.md) |
| Which declaration owns this destination? | [Path lookup](../reference/path-lookup.md) |
| How do I parse a result or detect failure? | [Output and exit codes](../reference/output-and-exit-codes.md) |
| When is the CLI downloaded or replaced? | [Wrapper and self-update](../reference/wrapper-and-self-update.md) |
| Which checkout, files and paths does the CLI read? | [Configuration](../reference/configuration-files-and-paths.md) |
| Which categories apply, and which entries win? | [Profile resolution](../reference/profile-resolution.md) and [Overlay resolution](../reference/overlay-resolution.md) |
| What can I override, and what persists? | [Environment variables](../reference/environment-variables.md) and [State and storage](../reference/state-and-storage.md) |
| When does dotfiles check or reload configuration? | [Validation and reloading](../reference/configuration-files-and-paths.md#validation-and-reloading) |
| What does one task manage, and how is it declared? | Its [task reference page](../reference/task-reference.md) |
| Why is a behavior or boundary designed this way, or what should not change? | [Design decisions](design-decisions.md) |
| Which checks should I run for a patch? | [Testing](testing.md) |
| How do I construct a regression? | [Writing tests](writing-tests.md) |
| How do I run focused mutations safely? | [Mutation testing](mutation-testing.md) |
| How do I verify a committed patch or run full commit hooks? | [Pre-push verification](pre-push-verification.md) |
| How do I add or test a custom Arch package recipe? | [Custom package recipes](custom-package-recipes.md) |
| How are custom Arch recipes discovered and prepared at runtime? | [Recipe versions](../reference/recipe-versions.md) and [Package recipes](../reference/package-recipes.md) |

A guide walks the reader through a job; a reference answers a lookup. Give the
full explanation one home and link to it from the other. Repeat a consequence
where it changes the reader's decision, not a disclaimer on every page. For
example, the overlay scripts task owns the script protocol, but anyone about to preview
an untrusted overlay still needs to know that the scripts execute.

## Verify behavior and transitions

Before writing, read the owning command or task, its resource, its config
decoder, and its tests. For task eligibility and dependencies, also check
[app/catalog.rs](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/catalog.rs)
or the [validation task list](https://github.com/sneivandt/dotfiles/blob/main/cli/src/app/commands/check.rs).
Never rely solely on older docs or an
upstream tool's manual to assume what dotfiles supports.

Trace the procedure from the reader's starting point: a fresh machine, an
existing installation, or a partially failed run. Three questions catch errors
that valid command syntax won't:

1. **What does the CLI know?** A task that doesn't apply is different from
   one that lacks a tool. A failed inspection doesn't mean the file is absent.
2. **What changes at this step?** A preview isn't a promise that apply will
   succeed. It can also have effects of its own, such as saving a profile or
   overlay path. Changing a declaration doesn't retarget an installed link.
3. **What's left for the next step?** For instance, removal can leave a copy
   that blocks a new link. Explain what to preserve, how to identify the
   intended destination, and how to tell when the old source is no longer needed.

Check the normal path and a realistic recovery path against code or an
isolated fixture, not your live home directory or package manager. Link to an
upstream manual for the tool's own behavior, to tracked source for an
implementation detail, and to a human guide rather than an agent skill for
instructions.

## Make examples reusable

Choose small examples that illustrate one decision at a time: familiar package
names, a simple Git setting, or a clearly fictional app usually teach faster
than a custom recipe or machine-specific unit.

Tell readers whether they are looking at a real excerpt (link its source), a
working example, or a sketch that omits setup. Name any tools or source files
the example needs. For user-supplied command arguments, use quoted shell
variables such as `"$run_id"` and explain what to set them to. Shells can
interpret angle brackets as redirection.

For configuration snippets, state which file they belong in and whether to
extend an existing array rather than duplicating a TOML table header or
replacing a whole file.

Keep exact identifiers wherever the underlying mechanism requires them (such as
registry value types, WinGet IDs, systemd unit suffixes, or config keys). Keep
real repository inventories clearly separated from generic format examples.

When an example is verified by automated tests, keep its code-fence language
and `title` filename intact. The
[documentation contracts](https://github.com/sneivandt/dotfiles/blob/main/cli/tests/docs_contracts.rs)
parse selected TOML and JSON blocks through the real loaders using synthetic
sources, and APM fragment tests validate the YAML blocks through the real
merger. Add a test case for any new consequential declaration instead of
copying snippets into disconnected fixtures that can drift.

Use `sh` for all Linux command fences, including commands that also work on
Windows. Name any required shell in the surrounding prose. Use `powershell`
for PowerShell commands and `text` for sample output.

Keep commands short with realistic defaults, noting the working directory
when it matters. Place high-consequence warnings (upgrades, replacements,
elevation, or script execution) right next to the command, and never include
private overlay content, credentials, or raw machine logs.

## Task reference pages

Keep a dedicated 1:1 reference page for each built-in task, even when the task
itself is small, so every selector has a stable, scannable contract. Group task
pages by domain in the Tasks sidebar rather than in one long alphabetical
list.

Start by explaining the domain and what the task manages in plain terms,
clarifying key distinctions up front (such as symlink vs. copy, enabling vs.
starting a service, or installing missing packages vs. upgrading installed
ones) rather than opening with Rust struct names.

Place the metadata summary table before detailed sections. State-changing task
tables list the selector, command membership, availability, blocking
dependencies, ordering waits, and source link; check-task tables list scope,
tool requirements, and dependencies. Keep cells short. Put the explanation
of an unusual ordering rule or failure mode in the body rather than making
the reader piece it together across columns.

| Section | What the reader needs |
|---|---|
| What it does / What it checks | Effects, prerequisites, ownership, failure modes, and explicit non-goals |
| Configuration | Owning file, a valid example where helpful, required fields, defaults, and conflict rules |
| Preview and apply / Run the check | A scoped command, starting assumptions, what to inspect, and side effects |
| Removal | Whether removal is supported, what ownership is checked, and what remains behind |

Adapt those headings to the task rather than inventing config sections for
fixed integrations or removal sections for checks. Overlay scripts also need
their protocol and code-execution risks explained clearly.

Use [Symlinks](../reference/symlinks.md) as a model for a
declaration-heavy page and [APM plugins](../reference/apm-plugins.md)
for a check task. Keep the selector index and shared scheduling model on
[Task catalog](../reference/task-reference.md) and domain details on each
task page, linking prerequisites by name and distinguishing blocking
dependencies from ordering-only waits.

## Help readers find the topic

Treat page titles, descriptions, and headings as reader-facing navigation aids
rather than boilerplate. Keep the `title` specific and aligned with the H1,
filename, and URL instead of inventing a separate SEO title.

Write a unique, plain-language `description` naming the reader's goal, the
tool or platform involved, and any key boundary. Pair acronyms with their
expanded names where natural (such as Arch User Repository and AUR, or
HKEY_CURRENT_USER and registry preferences). Avoid descriptions that merely
echo the title, pad out keywords, or strain prose to hit a character count.

The description feeds HTML metadata, social previews, and local search
alongside headings and body prose. Write headings that mirror real questions
and symptoms, and define unfamiliar terms in the body rather than trying to
stuff aliases into metadata (local search does not use a separate `keywords`
tag).

After changing metadata or navigation, build the site and test natural-language
queries alongside exact titles to confirm the right page surfaces prominently.
Keep representative queries in browser tests without pinning brittle full
rankings. Public routes keep canonical and social metadata, while only the
landing page (`/`) is listed in the sitemap and marked indexable; guide,
task, reference, and development pages emit `noindex, follow`, and `404` stays
excluded via `search: false` and `noindex, nofollow`.

## Write and review the page

Give every page frontmatter with a nonempty single-line `title` and
`description`, a single matching H1, and a lowercase hyphenated filename. Use
relative `.md` links between docs pages and full GitHub URLs for tracked repo
files. Refer to other pages by name rather than by sidebar position.

Lead with the common path, using direct sentences and task-oriented headings.
Explain *why* a choice matters in terms of an observable effect. For example,
“Keep the checkout: your installed links point into it” is more useful than
“A permanent checkout is required.” Use the same term across guides and
reference pages; don't alternate between “role,” “tier,” and “mode” to avoid
repeating “profile.”

Use a table for short values people compare. If each row reads like a
paragraph, try a list or short subsections instead. Use a diagram when a
relationship is easier to see than to describe, such as a home link pointing
into the checkout. Prefer a top-to-bottom flow with short labels, give it an
accessible title and description, and keep the essential point in nearby
prose. Check the result at phone width: contained scrolling can prevent page
overflow without making a diagram or table easy to read.

### Decide what needs code formatting

Don't use backticks to highlight a word or two in a sentence. Write “the
desktop profile” when describing a choice and `--profile desktop` when
showing how to make it. Use plain text for tool names, tasks, and concepts.
Reserve inline code for what the reader needs to type, match, or copy.

For example, write “Preview the home links” before a command. After it,
explain which destinations to check rather than naming the command and
every flag again.

Keep short literals inline. Give a command its own block when readers will
copy it, and use a block when indentation or line breaks carry meaning. Don't
show the same command in a table, a paragraph, and a block. Save warning
boxes for decisions where readers risk losing data, executing untrusted code,
or changing more than they expect. Keep the warning beside the relevant step.

Read a paragraph without its formatting. If it sounds like a list of flags,
explain the choice in words and move the exact syntax to one example or a
lookup table. Don't replace backticks with bold or quotation marks. Use
readable link labels, including filenames, without code inside the link.
Keep literal syntax and quoted output exact. Avoid canned filler like
"seamlessly", em dashes, decorative sentence breaks, heading ellipses,
long semicolon chains, and stacked emphasis. Vary the sentence rhythm
rather than repeating the same formula in every section.

### Review the published page

When adding or moving a page, update
[site configuration](https://github.com/sneivandt/dotfiles/blob/main/docs/.vitepress/config.mts)
and all incoming links without adding old-name redirects or alias headings,
then review the rendered outline, prev/next links, and search results.

Pick verification steps from
[Documentation site checks](testing.md#documentation-site). Pure prose edits
often only need link and metadata checks, while layout, syntax, navigation, or
search changes benefit from inspecting the built site at desktop and narrow
widths in both dark and light themes, checking diagram and callout contrast
alongside assets such as `terminal-screenshot.svg`. Read the page once as a
direct link and once as the next step from a neighboring guide. A direct
visitor shouldn't miss a prerequisite, and a reader following the sequence
shouldn't get the same introduction twice.

Keep key lookup headings at levels two and three so they appear in the page
outline. Place rare recovery paths after the main procedure, and start a fresh
heading afterward if later instructions apply to everyone. Let the site
footer handle reading order. Link to another page in the text when it helps
the reader make a decision or finish a step.

## Acceptance scenarios

When updating this guide or its agent skills, walk these scenarios against the
revised guidance (read-only or in isolated fixtures):

| Reader task | Essential facts the resulting explanation must preserve |
|---|---|
| Change a shell prompt or an editor shortcut | The opening lookup leads to the relevant source without requiring setup or an unrelated walkthrough. Explain which apps share the file and when edits take effect. |
| Switch an installed Git link to an overlay source | Exact-target declaration replacement differs from installed-link replacement; inspect and preserve the old destination, move only the intended link aside, repeat preview, and verify the new origin |
| Retire desktop links and return to base | Removal uses the original selection and copies current sources; base copies block link installation; preserve edits before clearing only the intended conflicts |
| Retry a partial service update | Select the failed run by stable ID, inspect predecessor failures, review dependency expansion, and explain that earlier changes remain |
| Document a task with no removal action | State what stops being managed and what persists; give no fictional remove command or rollback promise |
| Make a reference page discoverable without knowing its selector | Use a unique task-focused description and recognizable tool/platform terms; verify a natural-language query reaches the intended page and section |

Judge success by whether a real reader can complete the task and recognize the
outcome, not by hitting a rigid sentence or section count.
