#!/usr/bin/env python3
"""Check local inline Markdown links and heading anchors, preserving filenames."""

import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit

# Inline links/images only; unrelated external URLs remain out of scope.
_OPEN_WS = re.compile(r"[ \t]*(?:\n[ \t]*)?")
_TITLE_SEP = re.compile(r"(?:[ \t]+(?:\n[ \t]*)?|\n[ \t]*)")
_TITLE_RE = re.compile(
    r"""
    "(?:\\(?:.|(?=\n))|[^"\\\n]|\n(?![ \t]*\n))*"
  | '(?:\\(?:.|(?=\n))|[^'\\\n]|\n(?![ \t]*\n))*'
  | \((?:\\(?:.|(?=\n))|[^()\\\n]|\n(?![ \t]*\n))*\)
    """,
    re.VERBOSE,
)


def iter_inline_links(text):
    """Yield inline Markdown link/image targets with arbitrarily nested balanced parens."""
    n = len(text)
    pos = 0
    while True:
        start = text.find("](", pos)
        if start == -1:
            return
        i = _OPEN_WS.match(text, start + 2).end()
        if i >= n:
            return
        if text[i] == "<":
            close = text.find(">", i + 1)
            newline = text.find("\n", i + 1)
            if close == -1 or (newline != -1 and newline < close):
                pos = start + 2
                continue
            target = text[i + 1 : close]
            j = close + 1
        else:
            j = i
            depth = 0
            valid = True
            while j < n:
                ch = text[j]
                if ch == "\\":
                    if j + 1 >= n or text[j + 1] == "\n":
                        valid = False
                        break
                    j += 2
                    continue
                if ch in " \t\r\n":
                    break
                if ch == "(":
                    depth += 1
                    j += 1
                    continue
                if ch == ")":
                    if depth == 0:
                        break
                    depth -= 1
                    j += 1
                    continue
                j += 1
            if depth != 0 or j == i:
                valid = False
            if not valid:
                pos = start + 2
                continue
            target = text[i:j]

        sep_match = _TITLE_SEP.match(text, j)
        if sep_match:
            title_match = _TITLE_RE.match(text, sep_match.end())
            if title_match:
                j = title_match.end()
        j = _OPEN_WS.match(text, j).end()
        if j < n and text[j] == ")":
            yield target
            pos = j + 1
        else:
            pos = start + 2


def repository_destination(root, target):
    url = urlsplit(target)
    prefix = "/sneivandt/dotfiles/"
    if url.scheme != "https" or url.netloc != "github.com" or not url.path.startswith(prefix):
        return None
    parts = unquote(url.path[len(prefix) :]).split("/")
    if len(parts) < 3 or parts[0] not in {"blob", "tree"} or parts[1] != "main":
        return None
    relative = Path(*parts[2:])
    if relative.is_absolute() or ".." in relative.parts:
        raise ValueError("repository source path must stay inside the checkout")
    resolved = (root / relative).resolve()
    if not resolved.is_relative_to(root.resolve()):
        raise ValueError("repository source path resolves outside the checkout")
    return resolved, unquote(url.fragment), parts[0]


def markdown_files(root):
    if (
        subprocess.run(
            ["git", "-C", str(root), "rev-parse", "--is-inside-work-tree"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        ).returncode
        == 0
    ):
        paths = subprocess.check_output(
            [
                "git",
                "-C",
                str(root),
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
                "*.md",
            ]
        )
        return [
            root / os.fsdecode(path)
            for path in paths.split(b"\0")
            if path and (root / os.fsdecode(path)).is_file()
        ]
    return [path for path in root.rglob("*.md") if ".git" not in path.relative_to(root).parts]


def markdown_anchors(text):
    anchors = set()
    next_suffix = {}
    for line in strip_fenced_code(text).splitlines():
        heading = re.match(r"^ {0,3}#{1,6}\s+(.+)", line)
        if heading is None:
            continue
        slug = re.sub(r"\s+#+\s*$", "", heading[1]).strip(" \t").lower()
        slug = re.sub(r"<[^>]*>", "", slug)
        slug = re.sub(r"[`*~]", "", slug)
        slug = re.sub(r"[^\w -]", "", slug).replace(" ", "-")
        anchor = slug
        suffix = next_suffix.get(slug, 1)
        while anchor in anchors:
            anchor = f"{slug}-{suffix}"
            suffix += 1
        next_suffix[slug] = suffix
        anchors.add(anchor)
    return anchors


def _strip_inline_code_spans(text):
    """Mask CommonMark inline code spans while preserving newlines."""
    out = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "\\" and i + 1 < n:
            out.append(text[i : i + 2])
            i += 2
            continue
        if ch == "`":
            run_end = i
            while run_end < n and text[run_end] == "`":
                run_end += 1
            ticks = run_end - i
            close_start = -1
            j = run_end
            while j < n:
                if text[j] == "`":
                    k = j
                    while k < n and text[k] == "`":
                        k += 1
                    if k - j == ticks:
                        close_start = j
                        close_end = k
                        break
                    j = k
                else:
                    j += 1
            if close_start != -1:
                span = text[i:close_end]
                out.append("".join("\n" if c == "\n" else " " for c in span))
                i = close_end
                continue
            out.append(text[i:run_end])
            i = run_end
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def strip_fenced_code(text):
    """Remove fenced code blocks while preserving line numbers."""
    lines = text.splitlines(keepends=True)
    unfenced = []
    fence = None
    for line in lines:
        stripped = line.rstrip("\r\n")
        newline = line[len(stripped) :]
        if fence is None:
            match = re.match(r"^ {0,3}(`{3,}|~{3,})(.*)$", stripped)
            if match and not (match[1][0] == "`" and "`" in match[2]):
                fence = match[1]
                unfenced.append(newline)
                continue
            unfenced.append(line)
        else:
            close = re.match(r"^ {0,3}(`{3,}|~{3,})[ \t]*$", stripped)
            if close and close[1][0] == fence[0] and len(close[1]) >= len(fence):
                fence = None
            unfenced.append(newline)
    return "".join(unfenced)


def strip_markdown_code(text):
    """Remove fenced code blocks and inline code spans while preserving line numbers."""
    # Limit inline code span matching to individual paragraphs so an unclosed
    # backtick cannot mask real links in later paragraphs.
    parts = re.split(r"(\r?\n[ \t]*\r?\n)", strip_fenced_code(text))
    return "".join(
        part if idx % 2 == 1 else _strip_inline_code_spans(part) for idx, part in enumerate(parts)
    )


def check(root):
    failures = []
    root_resolved = root.resolve()
    for doc in markdown_files(root):
        text = strip_markdown_code(doc.read_text(encoding="utf-8"))
        for target in iter_inline_links(text):
            target = re.sub(r"\\([!\"#$%&'()*+,\-./:;<=>?@\[\]\\^_`{|}~])", r"\1", target)
            try:
                source = repository_destination(root, target)
            except ValueError as error:
                failures.append(
                    f"{doc.relative_to(root).as_posix()}: invalid repository source -> {target}: {error}"
                )
                continue
            if source is not None:
                resolved, fragment, kind = source
                if (
                    not resolved.exists()
                    or (kind == "blob" and not resolved.is_file())
                    or (kind == "tree" and not resolved.is_dir())
                ):
                    failures.append(
                        f"{doc.relative_to(root).as_posix()}: broken repository source -> {target}"
                    )
                elif fragment and resolved.is_file() and re.fullmatch(r"L\d+(?:-L\d+)?", fragment):
                    lines = [int(value) for value in re.findall(r"\d+", fragment)]
                    count = len(resolved.read_text(encoding="utf-8").splitlines())
                    if not 1 <= lines[0] <= lines[-1] <= count:
                        failures.append(
                            f"{doc.relative_to(root).as_posix()}: broken repository line range -> {target}"
                        )
                elif (
                    fragment
                    and resolved.is_file()
                    and resolved.suffix == ".md"
                    and fragment not in markdown_anchors(resolved.read_text(encoding="utf-8"))
                ):
                    failures.append(
                        f"{doc.relative_to(root).as_posix()}: broken repository anchor -> {target}"
                    )
                continue
            if re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*:", target) or target.startswith("//"):
                continue
            path, _, fragment = target.partition("#")
            path = unquote(path.split("?", 1)[0])
            resolved = (
                (root / path.lstrip("/") if path.startswith("/") else doc.parent / path)
                if path
                else doc
            )
            resolved_real = resolved.resolve()
            if not resolved_real.is_relative_to(root_resolved):
                failures.append(
                    f"{doc.relative_to(root).as_posix()}: link escapes repository -> {target}"
                )
            elif not resolved_real.exists():
                failures.append(f"{doc.relative_to(root).as_posix()}: broken link -> {target}")
            elif fragment and resolved_real.suffix == ".md":
                anchors = markdown_anchors(resolved_real.read_text(encoding="utf-8"))
                if unquote(fragment) not in anchors:
                    failures.append(
                        f"{doc.relative_to(root).as_posix()}: broken anchor -> {target}"
                    )
    return failures


if __name__ == "__main__":
    errors = check(Path(sys.argv[1]).resolve())
    for error in errors:
        print(error)
    sys.exit(bool(errors))
