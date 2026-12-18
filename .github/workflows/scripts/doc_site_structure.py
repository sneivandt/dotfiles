"""Structural contract checks for rendered documentation guides and task references."""

from __future__ import annotations

import re

HEADING_ORDER = (
    ("task-reference", "catalog-overview", "scheduling-model"),
    ("configuration-basics", "making-a-configuration-change", "files"),
    ("profiles-and-categories", "preview-a-different-profile", "automatic-categories"),
    ("cli-reference", "logs", "wrapper-bootstrap"),
    ("contributing", "2-find-the-owning-files", "development-setup"),
    ("testing", "fast-local-sequence", "specialized-checks"),
    ("agent-configuration", "deployment-targets", "validate-preview-and-apply"),
    ("agent-configuration", "what-a-preview-can-show", "configuration-fragments"),
    ("package-management", "logs-and-troubleshooting", "custom-arch-packages"),
    ("contributing", "contribution-workflow", "git-hooks"),
    ("commands-and-usage", "discover-tasks", "select-tasks"),
    ("commands-and-usage", "select-tasks", "update-lifecycle"),
    ("commands-and-usage", "control-what-advances", "move-a-checkout"),
    ("pre-push-verification", "baseline-and-prerequisites", "local-npm-tls-failures"),
)

NO_SKILL_READING_GUIDES = frozenset(
    {
        "contributing",
        "design-decisions",
        "adding-a-task",
        "application-settings",
        "custom-package-recipes",
        "pre-push-verification",
        "testing",
        "writing-documentation",
    }
)

EDIT_LINK_PREFIX = "https://github.com/sneivandt/dotfiles/edit/main/docs/content/"


def _check_task_reference_catalog(source_texts, pages, errors: list[str]) -> None:
    task_reference = pages.get("/task-reference.html")
    if task_reference is None or not task_reference.has_vp_doc:
        return
    catalog = next(
        (table for table in task_reference.doc_tables if "agent-settings" in table["text"]), None
    )
    if catalog is None:
        errors.append("/task-reference.html: missing update-task catalog table")
        return
    expected_update_tasks = sorted(
        stem
        for stem, text in source_texts.items()
        if stem not in {"task-reference", "overlay-scripts"}
        and re.search(r"^\| Selector \|", text, re.M)
        and re.search(r"^\| Commands \|.*`up`", text, re.M)
    )
    catalog_tasks: list[tuple[str, str]] = []
    for row in catalog["rows"]:
        href = row.get("href") or ""
        selector = row.get("code") or ""
        stem = href.rstrip("/").split("/")[-1].removesuffix(".html")
        catalog_tasks.append((stem, selector))
    actual_update_tasks = sorted(stem for stem, _ in catalog_tasks)
    if actual_update_tasks != expected_update_tasks:
        errors.append(
            f"/task-reference.html: update-task catalog {actual_update_tasks} "
            f"does not match task docs {expected_update_tasks}"
        )
    for stem, selector in catalog_tasks:
        route = f"/{stem}.html"
        page = pages.get(route)
        if page is None:
            continue
        if not (page.first_table_intro and page.first_table_intro.strip()):
            errors.append(
                f"{route}: expected introductory paragraph immediately before first table"
            )
        if not page.doc_tables or not selector or selector not in page.doc_tables[0]["text"]:
            errors.append(f"{route}: first table must mention selector {selector!r}")
        for anchor in ("what-it-does", "preview-and-apply", "removal"):
            if page.h2_ids.count(anchor) != 1:
                errors.append(f"{route}: expected one h2#{anchor}")
            if page.outline_links.count(f"#{anchor}") != 1:
                errors.append(f"{route}: expected one outline link to #{anchor}")
        if page.outline_links.count("#configuration") != page.h2_ids.count("configuration"):
            errors.append(
                f"{route}: outline link count for #configuration does not match h2#configuration"
            )


def check_doc_structure(root, sources, pages, errors: list[str]) -> None:
    """Validate rendered guide links, edit links, heading order, and task catalog."""
    source_texts = {source.stem: source.read_text(encoding="utf-8") for source in sources}
    for source in sources:
        route = "/" + source.stem + ".html"
        page = pages.get(route)
        if page is None:
            continue
        if page.boxed_code_links:
            errors.append(
                f"{route}: guide links must not wrap inline code ({page.boxed_code_links})"
            )
        if source.stem in NO_SKILL_READING_GUIDES and page.doc_skill_links:
            errors.append(
                f"{route}: guide must not assign repository skills as reading "
                f"({page.doc_skill_links})"
            )
        if source.stem not in {"404", "index"} and page.has_vp_doc:
            rel = source.relative_to(root / "docs/content").as_posix()
            expected_edit = EDIT_LINK_PREFIX + rel
            if page.edit_links != [expected_edit]:
                errors.append(
                    f"{route}: expected edit link {expected_edit!r}, found {page.edit_links}"
                )

    for guide, earlier, later in HEADING_ORDER:
        route = f"/{guide}.html"
        page = pages.get(route)
        if page is None or not page.has_vp_doc:
            continue
        if earlier not in page.id_order or later not in page.id_order:
            errors.append(f"{route}: missing ordered headings {earlier!r}, {later!r}")
        elif page.id_order.index(earlier) >= page.id_order.index(later):
            errors.append(f"{route}: expected #{earlier} before #{later}")

    _check_task_reference_catalog(source_texts, pages, errors)
