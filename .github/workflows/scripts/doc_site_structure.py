"""Structural contract checks for rendered documentation guides and task references."""

from __future__ import annotations

import re

NO_SKILL_READING_GUIDES = frozenset(
    {
        "contributing",
        "design-decisions",
        "adding-a-task",
        "find-a-setting",
        "shells",
        "alacritty-and-tmux",
        "visual-studio-code",
        "vim-and-neovim",
        "git",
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
        if not selector or not any(
            row["code"] == selector for table in page.doc_tables for row in table["rows"]
        ):
            errors.append(f"{route}: missing catalog selector {selector!r} in task tables")
        errors.extend(
            f"{route}: expected one outline link to #{anchor}"
            for anchor in page.h2_ids
            if page.outline_links.count(f"#{anchor}") != 1
        )


def check_doc_structure(root, sources, pages, errors: list[str]) -> None:
    """Validate rendered guide links, edit links, and task catalog."""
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

    _check_task_reference_catalog(source_texts, pages, errors)
