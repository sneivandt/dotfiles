#!/usr/bin/env python3
"""Check published routes, anchors, and local assets in the built docs site."""

import importlib.util
from pathlib import Path
import re
import runpy
import sys
from urllib.parse import unquote, urljoin, urlsplit


def _load_sibling(name: str):
    if name in sys.modules:
        return sys.modules[name]
    path = Path(__file__).resolve().with_name(f"{name}.py")
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        raise ImportError(f"Cannot load sibling module {name} from {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


_PARSER = _load_sibling("doc_site_parser")
_STRUCTURE = _load_sibling("doc_site_structure")

VOID_TAGS = _PARSER.VOID_TAGS
Page = _PARSER.Page
sitemap_urls = _PARSER.sitemap_urls
frontmatter_fields = _PARSER.frontmatter_fields
frontmatter_layout = _PARSER.frontmatter_layout
public_url_path = _PARSER.public_url_path
resolve_page_route = _PARSER.resolve_page_route

HEADING_ORDER = _STRUCTURE.HEADING_ORDER
NO_SKILL_READING_GUIDES = _STRUCTURE.NO_SKILL_READING_GUIDES
EDIT_LINK_PREFIX = _STRUCTURE.EDIT_LINK_PREFIX
check_doc_structure = _STRUCTURE.check_doc_structure


def _check_source_page(
    source: Path,
    pages: dict[str, Page],
    sidebar_routes: set[str],
    origin: str,
    heading_anchors,
    expected_urls: set[str],
    expected_nav_titles: dict[str, list[str]],
    errors: list[str],
) -> None:
    route = "/" + source.stem + ".html"
    public_route = public_url_path(route)
    if source.stem not in {"404", "index"} and public_route not in sidebar_routes:
        errors.append(f"{source.name}: missing from sidebar navigation")
    if route not in pages:
        errors.append(f"{source.name}: missing published route {route}")
        return
    page = pages[route]
    source_text = source.read_text(encoding="utf-8")
    fields = frontmatter_fields(source_text, source.name, errors)
    home_layout = source.stem == "index" and frontmatter_layout(source_text) == "home"
    if (
        source.stem != "404"
        and "description" in fields
        and page.descriptions != [fields["description"]]
    ):
        errors.append(f"{source.name}: rendered description does not match frontmatter")
    missing = (heading_anchors(source_text) - page.ids) if source.stem != "404" else set()
    if missing:
        errors.append(f"{route}: missing heading anchors {sorted(missing)}")
    if source.stem != "404" and page.h1_count != 1:
        errors.append(f"{route}: expected one page title, found {page.h1_count}")
    elif source.stem != "404":
        title = page.titles[0].strip().rstrip("#").strip()
        slug = re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")
        if source.stem != "index" and source.stem != slug:
            errors.append(f"{route}: filename and URL do not match title {title!r}")
        source_title = re.search(r"^# (.+)$", source_text, re.MULTILINE)
        if home_layout:
            if not title:
                errors.append(f"{route}: home layout hero title is empty")
            if source_title is not None:
                errors.append(
                    f"{source.name}: home layout should not declare a second Markdown H1"
                )
            if "title" in fields:
                expected_nav_titles[route] = [fields["title"]]
        else:
            if source_title is None or source_title[1] != title:
                errors.append(
                    f"{source.name}: Markdown title does not match page title {title!r}"
                )
            if "title" in fields and fields["title"] != title:
                errors.append(
                    f"{source.name}: frontmatter title does not match page title {title!r}"
                )
            expected_nav_titles[route] = [t.strip().rstrip("#").strip() for t in page.titles]

    errors.extend(
        f"{route}: missing site icon {icon}"
        for icon in ("/favicon.svg", "/favicon.png", "/favicon.ico")
        if icon not in page.icons
    )
    if "/apple-touch-icon.png" not in page.apple_touch_icons:
        errors.append(f"{route}: missing apple-touch-icon")
    if page.authors != ["Stuart Neivandt"]:
        errors.append(f"{route}: expected author 'Stuart Neivandt', found {page.authors}")
    if page.theme_colors != ["#1a1b26"]:
        errors.append(f"{route}: expected theme-color '#1a1b26', found {page.theme_colors}")
    if page.og_site_names != ["Dotfiles"]:
        errors.append(f"{route}: expected og:site_name 'Dotfiles', found {page.og_site_names}")

    robots_directives = {
        token.strip().lower()
        for value in page.robots
        for token in re.split(r"[,\s]+", value)
        if token.strip()
    }
    noindex = bool(robots_directives & {"noindex", "none"})
    nofollow = bool(robots_directives & {"nofollow", "none"})
    if source.stem == "404":
        if not (noindex and nofollow):
            errors.append(
                f"{route}: expected noindex, nofollow robots meta tag, found {page.robots}"
            )
        return

    canonical = origin + public_route
    expected_image = f"{origin}/assets/og-image.png"
    expected_type = "website" if source.stem == "index" else "article"
    if page.canonicals != [canonical]:
        errors.append(f"{route}: expected canonical URL {canonical}, found {page.canonicals}")
    if page.og_types != [expected_type]:
        errors.append(f"{route}: expected og:type {expected_type!r}, found {page.og_types}")
    if page.og_locales != ["en_US"]:
        errors.append(f"{route}: expected og:locale 'en_US', found {page.og_locales}")
    if page.og_urls != [canonical]:
        errors.append(f"{route}: expected og:url {canonical}, found {page.og_urls}")
    if page.og_images != [expected_image]:
        errors.append(f"{route}: expected og:image {expected_image}, found {page.og_images}")
    if page.twitter_cards != ["summary_large_image"]:
        errors.append(
            f"{route}: expected twitter:card 'summary_large_image', found {page.twitter_cards}"
        )
    if page.twitter_images != [expected_image]:
        errors.append(
            f"{route}: expected twitter:image {expected_image}, found {page.twitter_images}"
        )
    if source.stem == "index":
        expected_urls.add(canonical)
        if (
            noindex
            or nofollow
            or "index" not in robots_directives
            or "follow" not in robots_directives
        ):
            errors.append(
                f"{route}: landing page must allow indexing and following, found {page.robots}"
            )
    elif not noindex or nofollow or "follow" not in robots_directives:
        errors.append(f"{route}: non-home guide must emit noindex, follow, found {page.robots}")


def _check_page_links_and_assets(
    output: Path,
    pages: dict[str, Page],
    domain: str,
    origin: str,
    expected_nav_titles: dict[str, list[str]],
    errors: list[str],
) -> None:
    for route, page in pages.items():
        base_url = origin + public_url_path(route)
        if page.duplicates:
            errors.append(f"{route}: duplicate IDs {sorted(page.duplicates)}")
        for href, label in page.nav_links:
            target_route = resolve_page_route(urlsplit(urljoin(base_url, href)).path)
            target_titles = expected_nav_titles.get(target_route)
            if target_titles is not None and target_titles != [label]:
                errors.append(f"{route}: navigation label {label!r} does not match {href}")
        for target in page.links + page.assets:
            url = urlsplit(urljoin(base_url, target))
            if url.scheme not in {"http", "https"} or url.netloc != domain:
                continue
            path = unquote(url.path)
            if path.endswith(".html"):
                errors.append(f"{route}: expected clean URL without .html, found {target}")
                continue
            page_route = resolve_page_route(path)
            if path.endswith("/"):
                destination = output / page_route.lstrip("/")
            else:
                destination = output / path.lstrip("/")
                if not destination.is_file():
                    destination = output / page_route.lstrip("/")
            if not destination.is_file():
                errors.append(f"{route}: broken destination {target}")
            elif (
                url.fragment
                and page_route in pages
                and unquote(url.fragment) not in pages[page_route].ids
            ):
                errors.append(f"{route}: broken anchor {target}")


def check_site(root: Path) -> list[str]:
    output = root / "docs/dist"
    domain = (root / "docs/public/CNAME").read_text(encoding="utf-8").strip()
    origin = f"https://{domain}"
    pages = {
        "/" + path.relative_to(output).as_posix(): Page(path.read_text(encoding="utf-8"))
        for path in output.rglob("*.html")
    }
    errors: list[str] = []
    if "/index.html" not in pages:
        return ["Missing built homepage; run npm --prefix docs run build first"]
    if not (root / "docs/content/index.md").is_file():
        errors.append("Missing Markdown homepage docs/content/index.md")
    sidebar_routes = {
        urlsplit(urljoin(origin + public_url_path(route), href)).path
        for route, page in pages.items()
        for href, _ in page.nav_links
    }
    homepage = pages["/index.html"]
    if homepage.site_title_links != [("/", "Dotfiles")]:
        errors.append("Homepage header must link to the introduction with the site title")
    if "/" in sidebar_routes or "/index.html" in sidebar_routes:
        errors.append("Homepage must not appear in sidebar navigation")
    indexed_urls = sitemap_urls(output, origin, errors)
    robots = output / "robots.txt"
    if not robots.is_file():
        errors.append("Missing published robots.txt")
    elif not re.search(
        rf"(?im)^sitemap:\s*{re.escape(origin)}/sitemap-index\.xml\s*$",
        robots.read_text(encoding="utf-8"),
    ):
        errors.append("Published robots.txt does not declare the canonical sitemap")
    expected_urls: set[str] = set()
    expected_nav_titles: dict[str, list[str]] = {}
    heading_anchors = runpy.run_path(str(Path(__file__).with_name("check-doc-links.py")))[
        "markdown_anchors"
    ]
    sources = sorted((root / "docs/content").rglob("*.md"))
    if len({source.stem for source in sources}) != len(sources):
        errors.append("Documentation source filenames must be unique across sections")
    expected_routes = {"/" + source.stem + ".html" for source in sources}
    if set(pages) != expected_routes:
        errors.append(
            f"Published routes differ from flat source routes: "
            f"missing={sorted(expected_routes - set(pages))}, "
            f"extra={sorted(set(pages) - expected_routes)}"
        )
    for source in sources:
        _check_source_page(
            source,
            pages,
            sidebar_routes,
            origin,
            heading_anchors,
            expected_urls,
            expected_nav_titles,
            errors,
        )
    if indexed_urls != expected_urls:
        errors.append(
            f"Sitemap URLs differ from indexable landing URL: "
            f"missing={sorted(expected_urls - indexed_urls)}, "
            f"extra={sorted(indexed_urls - expected_urls)}"
        )
    _check_page_links_and_assets(output, pages, domain, origin, expected_nav_titles, errors)
    check_doc_structure(root, sources, pages, errors)
    published_cname = output / "CNAME"
    if (
        not published_cname.is_file()
        or published_cname.read_text(encoding="utf-8").strip() != domain
    ):
        errors.append("The published CNAME does not match docs/public/CNAME")
    return errors


if __name__ == "__main__":
    failures = check_site(Path(sys.argv[1]).resolve())
    for failure in failures:
        print(failure)
    if not failures:
        print("Published documentation routes, anchors, and assets are valid")
    sys.exit(bool(failures))
