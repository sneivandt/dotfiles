#!/usr/bin/env python3
"""Validate the repository's deliberately small YAML frontmatter convention.

Accept a plain name and an indented block description only. Reject unsupported
YAML forms rather than partially interpreting general YAML without a parser.
"""

from pathlib import Path
import re
import sys

NAME = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")
BACKTICK_TOKEN = re.compile(r"`([^`]+)`")
RESERVED = {"true", "false", "yes", "no", "on", "off", "null"}


def metadata(text):
    lines = text.splitlines()
    if not lines or lines[0] != "---":
        raise ValueError("missing opening frontmatter delimiter")
    try:
        end = lines.index("---", 1)
    except ValueError as error:
        raise ValueError("missing closing frontmatter delimiter") from error
    fields = {}
    index = 1
    while index < end:
        line = lines[index]
        if not line.strip():
            index += 1
            continue
        match = re.fullmatch(r"(name|description): (.+)", line)
        if match is None:
            raise ValueError("expected only name and description metadata keys")
        key, value = match.groups()
        if key in fields:
            raise ValueError(f"duplicate metadata key: {key}")
        index += 1
        if key == "name":
            if not NAME.fullmatch(value) or value in RESERVED:
                raise ValueError("name must be a plain lowercase hyphenated string")
        else:
            if value not in {">", ">-", ">+", "|", "|-", "|+"}:
                raise ValueError("description must use an indented YAML block (> or |)")
            body = []
            while index < end and (not lines[index].strip() or lines[index].startswith("  ")):
                body.append(lines[index])
                index += 1
            if not any(line.strip() for line in body):
                raise ValueError("description must not be empty")
            # Fixed indentation avoids accepting tabs/indentation indicators as
            # though they were ordinary YAML block content.
            if any(
                line.strip()
                and (not line.startswith("  ") or line.startswith("   ") or "\t" in line[:2])
                for line in body
            ):
                raise ValueError("description lines must use two-space indentation")
            value = "\n".join(line[2:] for line in body)
        fields[key] = value
    missing = {"name", "description"} - fields.keys()
    if missing:
        raise ValueError("missing required metadata: " + ", ".join(sorted(missing)))
    return fields


def check(root):
    skills = root / ".agents/skills"
    files = sorted(skills.glob("*/SKILL.md"))
    failures = []
    names = {}
    if not files:
        return [".agents/skills: no skill entry points found"]
    for path in files:
        label = str(path.relative_to(root))
        try:
            fields = metadata(path.read_text(encoding="utf-8"))
        except (ValueError, OSError) as error:
            failures.append(f"{label}: {error}")
            continue
        name = fields["name"]
        if name != path.parent.name:
            failures.append(f"{label}: name {name!r} does not match directory {path.parent.name!r}")
        if name in names:
            failures.append(f"{label}: duplicate skill name {name!r}; also in {names[name]}")
        names[name] = label
    failures.extend(check_routing_cases(root, names))
    return failures


def _is_unknown_skill_ref(token, names):
    return (
        "-" in token
        and token not in RESERVED
        and token not in names
        and bool(NAME.fullmatch(token))
    )


def check_routing_cases(root, names):
    routing_path = root / ".agents/skills/skill-maintenance/routing-cases.md"
    if not routing_path.is_file():
        return []
    label = str(routing_path.relative_to(root))
    failures = []
    for line_number, raw_line in enumerate(
        routing_path.read_text(encoding="utf-8").splitlines(), start=1
    ):
        line = raw_line.strip()
        if not line.startswith("|") or not line.endswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if len(cells) < 2:
            continue
        if cells[0] == "Request" or all(set(cell) <= {"-", ":"} for cell in cells):
            continue
        primary_tokens = BACKTICK_TOKEN.findall(cells[1])
        if not primary_tokens:
            failures.append(
                f"{label}:{line_number}: primary skill column must name a skill in backticks"
            )
            continue
        failures.extend(
            f"{label}:{line_number}: unknown primary skill {token!r}"
            for token in primary_tokens
            if token not in names
        )
        if len(cells) >= 3:
            failures.extend(
                f"{label}:{line_number}: unknown companion or boundary skill {token!r}"
                for token in BACKTICK_TOKEN.findall(cells[2])
                if _is_unknown_skill_ref(token, names)
            )
    return failures


if __name__ == "__main__":
    root = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path(__file__).resolve().parents[4]
    errors = check(root)
    for error in errors:
        print(error)
    if not errors:
        print("Repository skill metadata passed")
    sys.exit(bool(errors))
