"""Determine CLI publication from the last release, independently of job scheduling."""

import os
from pathlib import Path
import subprocess

PUBLISHING_INPUTS = {
    ".github/workflows/release.yml",
    ".github/workflows/scripts/release_inputs.py",
    ".github/workflows/scripts/linux/classify-release.sh",
    ".github/workflows/scripts/linux/release-tag.sh",
}
BUILD_INPUTS = {"Cargo.toml", "Cargo.lock", "build.rs", "rust-toolchain", "rust-toolchain.toml"}
NON_BINARY_FILES = {
    ".editorconfig",
    ".gitattributes",
    ".gitignore",
    ".rustfmt.toml",
    "LICENSE",
    "dotfiles.ps1",
    "dotfiles.sh",
    "rustfmt.toml",
}


def binary_input(path: str) -> bool:
    if path.startswith("cli/"):
        if path.startswith(("cli/tests/", "cli/benches/")) or path in {
            "cli/deny.toml",
            "cli/rustfmt.toml",
            "cli/.gitignore",
        }:
            return False
        # Markdown under src can be compiled into the CLI.
        return path.startswith("cli/src/") or not path.endswith(".md")
    return path in BUILD_INPUTS or path.startswith(".cargo/")


def release_input(path: str) -> bool:
    if path in PUBLISHING_INPUTS or binary_input(path):
        return True
    # Unknown roots may introduce build inputs. Keep the fallback conservative.
    return not (
        path in NON_BINARY_FILES
        or path.endswith(".md")
        or path.startswith(
            (
                ".agents/",
                ".codex/",
                ".github/",
                ".vscode/",
                "cli/",
                "conf/",
                "docs/",
                "hooks/",
                "packages/",
                "symlinks/",
                "system/",
                "tests/",
            )
        )
    )


def changed_paths(root: str, base: str, head: str) -> list[str]:
    # Include removed paths and both sides of renames, without Git's quoting or
    # newline ambiguity. Never turn an invalid comparison into a successful skip.
    result = subprocess.run(
        ["git", "-C", root, "diff", "--name-only", "--no-renames", "-z", base, head, "--"],
        check=True,
        stdout=subprocess.PIPE,
    )
    return [os.fsdecode(path) for path in result.stdout.split(b"\0") if path]


if __name__ == "__main__":
    paths = changed_paths(os.environ["DIR"], os.environ["BASE_SHA"], os.environ["HEAD_SHA"])
    publish = any(map(release_input, paths))
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        print(f"run_release={str(publish).lower()}", file=output)
