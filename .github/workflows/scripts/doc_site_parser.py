"""HTML page parser, frontmatter helpers, and sitemap utilities for docs site checks."""

from __future__ import annotations

from html.parser import HTMLParser
import re
from urllib.parse import urlsplit
from xml.etree import ElementTree

VOID_TAGS = frozenset(
    {
        "area",
        "base",
        "br",
        "col",
        "embed",
        "hr",
        "img",
        "input",
        "link",
        "meta",
        "param",
        "source",
        "track",
        "wbr",
    }
)


class Page(HTMLParser):
    """Extract structural, SEO, navigation, link, and asset metadata from built HTML."""

    def __init__(self, text: str) -> None:
        super().__init__()
        self.ids: set[str] = set()
        self.id_order: list[str] = []
        self.duplicates: set[str] = set()
        self.links: list[str] = []
        self.assets: list[str] = []
        self.h1_count = 0
        self.titles: list[str] = []
        self.h2_ids: list[str] = []
        self.nav_links: list[tuple[str, str]] = []
        self.outline_links: list[str] = []
        self.edit_links: list[str] = []
        self.boxed_code_links: list[str] = []
        self.doc_skill_links: list[str] = []
        self.doc_tables: list[dict[str, object]] = []
        self.first_table_intro: str | None = None
        self.has_vp_doc = False
        self.site_title_links: list[tuple[str, str]] = []
        self.icons: list[str] = []
        self.apple_touch_icons: list[str] = []
        self.authors: list[str] = []
        self.theme_colors: list[str] = []
        self.robots: list[str] = []
        self.canonicals: list[str] = []
        self.descriptions: list[str] = []
        self.og_types: list[str] = []
        self.og_site_names: list[str] = []
        self.og_locales: list[str] = []
        self.og_urls: list[str] = []
        self.og_images: list[str] = []
        self.twitter_cards: list[str] = []
        self.twitter_images: list[str] = []
        self.in_title = False
        self.in_nav = False
        self.in_outline = False
        self.nav_link: list[str] | None = None
        self.site_title_link: list[str] | None = None
        self._depth = 0
        self._vp_doc_depth: int | None = None
        self._vp_doc_body_depth: int | None = None
        self._edit_link_depth: int | None = None
        self._doc_link_href: str | None = None
        self._doc_link_depth: int | None = None
        self._doc_link_has_code = False
        self._last_block: tuple[str, str] | None = None
        self._active_p_text: list[str] | None = None
        self._active_p_depth: int | None = None
        self._table: dict[str, object] | None = None
        self._table_depth: int | None = None
        self._in_tbody = False
        self._row: dict[str, object] | None = None
        self._row_code: list[str] | None = None
        self._row_code_depth: int | None = None
        self.feed(text)

    def handle_starttag(self, tag: str, attributes: list[tuple[str, str | None]]) -> None:
        attrs = {k: (v or "") for k, v in attributes}
        classes = set(attrs.get("class", "").split())
        is_void = tag in VOID_TAGS
        if not is_void:
            self._depth += 1
        depth = self._depth

        if identifier := attrs.get("id"):
            if identifier in self.ids:
                self.duplicates.add(identifier)
            self.ids.add(identifier)
            self.id_order.append(identifier)

        if self._vp_doc_depth is None and tag == "div" and "vp-doc" in classes:
            self.has_vp_doc = True
            self._vp_doc_depth = depth
        elif (
            self._vp_doc_depth is not None
            and self._vp_doc_body_depth is None
            and tag == "div"
            and depth == self._vp_doc_depth + 1
        ):
            self._vp_doc_body_depth = depth

        if self._edit_link_depth is None and tag == "div" and "edit-link" in classes:
            self._edit_link_depth = depth

        in_doc = self._vp_doc_depth is not None
        if in_doc and tag == "h2" and (identifier := attrs.get("id")):
            self.h2_ids.append(identifier)

        if (
            self._vp_doc_body_depth is not None
            and depth == self._vp_doc_body_depth + 1
            and self._table is None
        ):
            if tag == "p":
                self._active_p_text = []
                self._active_p_depth = depth
            elif tag == "table":
                if self.first_table_intro is None and not self.doc_tables:
                    if self._last_block and self._last_block[0] == "p":
                        self.first_table_intro = self._last_block[1]
                    else:
                        self.first_table_intro = ""
                self._last_block = ("table", "")
            else:
                self._last_block = (tag, "")

        if in_doc and tag == "table" and self._table is None:
            self._table = {"text": [], "rows": []}
            self._table_depth = depth
        elif self._table is not None:
            if tag == "tbody":
                self._in_tbody = True
            elif tag == "tr" and self._in_tbody and self._row is None:
                self._row = {"code": None, "href": None, "text": []}
            elif self._row is not None:
                if tag == "code" and self._row["code"] is None and self._row_code is None:
                    self._row_code = []
                    self._row_code_depth = depth
                elif tag == "a" and self._row["href"] is None and attrs.get("href"):
                    self._row["href"] = attrs["href"]

        if tag == "h1":
            self.h1_count += 1
            self.titles.append("")
            self.in_title = True
        if tag == "nav":
            if attrs.get("id") == "VPSidebarNav":
                self.in_nav = True
            if "VPDocAsideOutline" in classes:
                self.in_outline = True
        if tag == "a" and attrs.get("href"):
            href = attrs["href"]
            self.links.append(href)
            if self.in_nav:
                self.nav_link = [href, ""]
            if self.in_outline and "outline-link" in classes:
                self.outline_links.append(href)
            if self._edit_link_depth is not None:
                self.edit_links.append(href)
            if in_doc:
                if "/.agents/skills/" in href and "/SKILL.md" in href:
                    self.doc_skill_links.append(href)
                if self._doc_link_depth is None:
                    self._doc_link_href = href
                    self._doc_link_depth = depth
                    self._doc_link_has_code = False
            if "title" in classes:
                self.site_title_link = [href, ""]
        if tag == "code" and self._doc_link_depth is not None:
            self._doc_link_has_code = True
        if tag in {"script", "img"} and attrs.get("src"):
            self.assets.append(attrs["src"])
        if tag == "link" and attrs.get("href"):
            relations = attrs.get("rel", "").split()
            if "canonical" in relations:
                self.canonicals.append(attrs["href"])
            if "stylesheet" in relations or "icon" in relations or "apple-touch-icon" in relations:
                self.assets.append(attrs["href"])
            if "icon" in relations:
                self.icons.append(attrs["href"])
            if "apple-touch-icon" in relations:
                self.apple_touch_icons.append(attrs["href"])
        if tag == "meta":
            self._record_meta(attrs)

    def _record_meta(self, attrs: dict[str, str]) -> None:
        name = attrs.get("name", "").lower()
        prop = attrs.get("property", "").lower()
        content = attrs.get("content", "")
        if name in {"robots", "googlebot"}:
            self.robots.append(content)
        elif name == "author":
            self.authors.append(content)
        elif name == "theme-color":
            self.theme_colors.append(content)
        elif name == "description":
            self.descriptions.append(content)
        elif name == "twitter:card":
            self.twitter_cards.append(content)
        elif name == "twitter:image":
            self.twitter_images.append(content)
            if content:
                self.assets.append(content)
        if prop == "og:type":
            self.og_types.append(content)
        elif prop == "og:site_name":
            self.og_site_names.append(content)
        elif prop == "og:locale":
            self.og_locales.append(content)
        elif prop == "og:url":
            self.og_urls.append(content)
        elif prop == "og:image":
            self.og_images.append(content)
            if content:
                self.assets.append(content)

    def handle_data(self, text: str) -> None:
        if self.in_title:
            self.titles[-1] += text.replace("\u200b", "")
        if self.nav_link is not None:
            self.nav_link[1] += text
        if self.site_title_link is not None:
            self.site_title_link[1] += text
        if self._active_p_text is not None:
            self._active_p_text.append(text)
        if self._table is not None:
            self._table["text"].append(text)
            if self._row is not None:
                self._row["text"].append(text)
                if self._row_code is not None:
                    self._row_code.append(text)

    def handle_endtag(self, tag: str) -> None:
        if tag in VOID_TAGS:
            return
        depth = self._depth
        if tag == "h1":
            self.in_title = False
        if tag == "nav":
            self.in_nav = False
            self.in_outline = False
        if tag == "a" and self.nav_link is not None:
            href, label = self.nav_link
            self.nav_links.append((href, " ".join(label.split())))
            self.nav_link = None
        if tag == "a" and self.site_title_link is not None:
            href, label = self.site_title_link
            self.site_title_links.append((href, " ".join(label.split())))
            self.site_title_link = None
        if self._doc_link_depth == depth and tag == "a":
            if self._doc_link_has_code and self._doc_link_href is not None:
                self.boxed_code_links.append(self._doc_link_href)
            self._doc_link_href = None
            self._doc_link_depth = None
            self._doc_link_has_code = False
        if self._active_p_depth == depth and tag == "p":
            self._last_block = ("p", " ".join("".join(self._active_p_text or []).split()))
            self._active_p_text = None
            self._active_p_depth = None
        if self._row_code_depth == depth and tag == "code":
            if self._row is not None:
                self._row["code"] = "".join(self._row_code or []).strip()
            self._row_code = None
            self._row_code_depth = None
        if self._table is not None:
            if tag == "tr" and self._row is not None:
                self._row["text"] = " ".join("".join(self._row["text"]).split())
                self._table["rows"].append(self._row)
                self._row = None
            elif tag == "tbody":
                self._in_tbody = False
            elif self._table_depth == depth and tag == "table":
                self.doc_tables.append(
                    {
                        "text": " ".join("".join(self._table["text"]).split()),
                        "rows": self._table["rows"],
                    }
                )
                self._table = None
                self._table_depth = None
                self._in_tbody = False
        if self._edit_link_depth == depth and tag == "div":
            self._edit_link_depth = None
        if self._vp_doc_body_depth == depth and tag == "div":
            self._vp_doc_body_depth = None
        if self._vp_doc_depth == depth and tag == "div":
            self._vp_doc_depth = None
        self._depth = max(0, self._depth - 1)


def sitemap_urls(output, origin: str, errors: list[str]) -> set[str]:
    """Parse sitemap-index.xml and its child sitemaps under output."""
    index = output / "sitemap-index.xml"
    if not index.is_file():
        errors.append("Missing published sitemap-index.xml")
        return set()
    try:
        namespaces = {"s": "http://www.sitemaps.org/schemas/sitemap/0.9"}
        sitemap_files = [
            item.text for item in ElementTree.parse(index).findall(".//s:loc", namespaces)
        ]
        if not sitemap_files:
            errors.append("Published sitemap index contains no sitemaps")
        urls: list[str] = []
        for item in sitemap_files:
            location = urlsplit(item or "")
            if not (item or "").startswith(origin + "/") or ".." in location.path.split("/"):
                errors.append(f"Invalid sitemap location {item!r}")
                continue
            child = output / location.path.lstrip("/")
            if not child.is_file():
                errors.append(f"Missing published sitemap {item}")
                continue
            urls.extend(
                tag.text
                for tag in ElementTree.parse(child).findall(".//s:loc", namespaces)
                if tag.text is not None
            )
        return set(urls)
    except ElementTree.ParseError as error:
        errors.append(f"Invalid published sitemap XML: {error}")
        return set()


def frontmatter_fields(text: str, filename: str, errors: list[str]) -> dict[str, str]:
    """Extract required single-line title and description frontmatter fields."""
    header = re.match(r"\A---\r?\n(.*?)\r?\n---(?:\r?\n|$)", text, re.S)
    fields: dict[str, str] = {}
    for key in ("title", "description"):
        matches = re.findall(rf"^{key}:[ \t]*(.*)$", header[1], re.M) if header else []
        value = matches[0].strip() if len(matches) == 1 else ""
        if len(value) >= 2 and value[0] == value[-1] and value[0] in "'\"":
            value = value[1:-1].strip()
        if not value or value in {">", "|", ">-", "|-", ">+", "|+"}:
            errors.append(f"{filename}: expected one nonempty single-line frontmatter {key}")
        else:
            fields[key] = value
    return fields


def frontmatter_layout(text: str) -> str | None:
    """Return the frontmatter layout field value, if present."""
    header = re.match(r"\A---\r?\n(.*?)\r?\n---(?:\r?\n|$)", text, re.S)
    if not header:
        return None
    match = re.search(r"^layout:[ \t]*(.*?)[ \t]*$", header[1], re.M)
    return match[1].strip("'\"") if match else None


def public_url_path(route: str) -> str:
    """Convert a built HTML route path into its canonical clean URL path."""
    return "/" if route == "/index.html" else route.removesuffix(".html")


def resolve_page_route(path: str) -> str:
    """Convert a clean URL path into its built HTML route path."""
    if path.endswith("/"):
        return path + "index.html"
    return path if path.endswith(".html") else path + ".html"
