#!/usr/bin/env python3
"""Static-analysis and workflow lint runners shared by CI, hooks, and tests/check.py."""

from __future__ import annotations

import argparse
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys

SCRIPTS_DIR = Path(__file__).resolve().parent
DEFAULT_ROOT = SCRIPTS_DIR.parents[2]
DIM = "\033[2m"
NC = "\033[0m"


def _load_ci_metadata():
    if "ci_metadata" in sys.modules:
        return sys.modules["ci_metadata"]
    path = SCRIPTS_DIR / "ci_metadata.py"
    spec = importlib.util.spec_from_file_location("ci_metadata", path)
    if spec is None or spec.loader is None:
        raise ImportError(f"Cannot load ci_metadata from {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _run(argv: list[str], *, cwd: Path) -> int:
    try:
        return subprocess.run(argv, cwd=cwd, check=False).returncode
    except OSError as error:
        print(f"ERROR: cannot execute {argv[0]}: {error}", file=sys.stderr)
        return 1


def _skip(message: str) -> int:
    print(f"{DIM}{message}{NC}")
    return 0


def _resolve_script(root: Path, rel: str) -> Path:
    candidate = root / rel
    return candidate if candidate.is_file() else DEFAULT_ROOT / rel


def _resolve_config(root: Path, config_root: Path | None, rel: str) -> str | None:
    candidate = root / rel
    if candidate.is_file():
        return str(candidate)
    if config_root is not None:
        fallback = config_root / rel
        if fallback.is_file():
            return str(fallback)
    return None


def _safe_rel(files: list[str]) -> list[str]:
    return [f"./{path}" if path.startswith("-") else path for path in files]


def _prefixed_rel(files: list[str]) -> list[str]:
    return [f"./{path}" for path in files]


def _has_qt6_qmllint() -> bool:
    qt_root = os.environ.get("QT_ROOT_DIR")
    if qt_root and os.access(Path(qt_root) / "bin" / "qmllint", os.X_OK):
        return True
    if os.access(Path("/usr/lib/qt6/bin/qmllint"), os.X_OK):
        return True
    if shutil.which("qmllint6") is not None:
        return True
    candidate = shutil.which("qmllint")
    if candidate is None:
        return False
    result = subprocess.run(
        [candidate, "--help"],
        capture_output=True,
        text=True,
        check=False,
    )
    return "--ignore-settings" in (result.stdout + result.stderr)


def check_shell(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    del config_root
    if skip_missing and shutil.which("shellcheck") is None:
        return _skip("Skipping ShellCheck: shellcheck not installed.")
    if files is not None and not files:
        return 0
    script = _resolve_script(root, ".github/workflows/scripts/shellcheck.sh")
    if files is not None:
        print("Running ShellCheck...")
        return _run(["sh", str(script), *_prefixed_rel(files)], cwd=root)
    return _run(["sh", str(script), "--root", str(root)], cwd=root)


def check_zsh(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    del config_root
    if shutil.which("zsh") is None:
        if skip_missing:
            return _skip("Skipping Zsh syntax checks: zsh not installed.")
        print("ERROR: zsh is not installed; cannot check Zsh syntax", file=sys.stderr)
        return 1
    if files is None:
        meta = _load_ci_metadata()
        targets = meta.zsh_inputs(root)
    else:
        targets = _safe_rel(files)
    if not targets:
        return 0
    if files is not None:
        print("Running Zsh syntax checks...")
    for path in targets:
        code = _run(["zsh", "-n", path], cwd=root)
        if code != 0:
            return code
    return 0


def check_powershell(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    del config_root
    if shutil.which("pwsh") is None:
        if skip_missing:
            return _skip("Skipping PSScriptAnalyzer: pwsh not installed.")
        print("ERROR: pwsh is not installed; cannot run PSScriptAnalyzer", file=sys.stderr)
        return 1
    if files is not None and not files:
        return 0
    script = _resolve_script(root, ".github/workflows/scripts/psscriptanalyzer.ps1")
    if files is not None:
        print("Running PSScriptAnalyzer...")
        return _run(["pwsh", "-NoProfile", "-File", str(script), *_prefixed_rel(files)], cwd=root)
    return _run(["pwsh", "-NoProfile", "-File", str(script), "-Root", str(root)], cwd=root)


def check_python(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    if skip_missing and shutil.which("ruff") is None:
        return _skip("Skipping Ruff: ruff not installed.")
    if files is not None:
        if not files:
            return 0
        print("Running Ruff...")
        targets = _safe_rel(files)
        config = _resolve_config(root, config_root, ".github/linters/ruff.toml")
        config_args = ["--config", config] if config else []
        status = _run(["ruff", "check", *config_args, "--", *targets], cwd=root)
        if status != 0:
            return status
        return _run(["ruff", "format", "--check", *config_args, "--", *targets], cwd=root)
    meta = _load_ci_metadata()
    targets = meta.ruff_inputs(root)
    config = str(root / ".github/linters/ruff.toml")
    status = _run(["ruff", "check", "--config", config, "--", *targets], cwd=root)
    fmt_status = _run(["ruff", "format", "--check", "--config", config, "--", *targets], cwd=root)
    return status or fmt_status


def check_lua(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    if skip_missing and shutil.which("luacheck") is None:
        return _skip("Skipping Luacheck: luacheck not installed.")
    if files is not None:
        if not files:
            return 0
        print("Running Luacheck...")
        targets = _safe_rel(files)
        config = _resolve_config(root, config_root, ".github/linters/luacheckrc")
        config_args = ["--config", config] if config else []
        return _run(["luacheck", *config_args, "--", *targets], cwd=root)
    targets = []
    for base in ("symlinks", "tests"):
        directory = root / base
        if directory.is_dir():
            targets.extend(str(path) for path in sorted(directory.rglob("*.lua")) if path.is_file())
    if not targets:
        return 0
    config = str(root / ".github/linters/luacheckrc")
    return _run(["luacheck", "--config", config, "--", *targets], cwd=root)


def check_structured(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    del skip_missing, config_root
    script = _resolve_script(root, ".github/workflows/scripts/check-structured-files.py")
    if files is not None:
        if not files or not script.is_file():
            return 0
        print("Running structured file checks...")
        return _run([sys.executable, "-B", str(script), *_safe_rel(files)], cwd=root)
    return _run([sys.executable, "-B", str(script), "--root", str(root)], cwd=root)


def check_qml(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    del config_root
    if skip_missing and not _has_qt6_qmllint():
        return _skip("Skipping qmllint: Qt 6 qmllint not installed.")
    script = _resolve_script(root, "tests/desktop/quickshell/test-desktop-qml.sh")
    if files is not None:
        if not files or not script.is_file():
            return 0
        print("Running qmllint...")
        return _run(["sh", str(script), "--lint-only", "--root", str(root), "--", *files], cwd=root)
    return _run(["sh", str(script), "--lint-only", "--root", str(root)], cwd=root)


def check_workflows(
    root: Path,
    *,
    files: list[str] | None = None,
    skip_missing: bool = False,
    config_root: Path | None = None,
) -> int:
    del config_root
    if skip_missing and shutil.which("actionlint") is None:
        return _skip("Skipping actionlint: actionlint not installed.")
    if files is not None:
        if not files:
            return 0
        workflows = _safe_rel(files)
    else:
        workflows_dir = root / ".github/workflows"
        meta = _load_ci_metadata()
        workflows = (
            sorted(
                str(path)
                for path in workflows_dir.iterdir()
                if path.is_file() and meta.workflow_file(path.relative_to(root).as_posix())
            )
            if workflows_dir.is_dir()
            else []
        )
        if not workflows:
            return 0
    shellcheck = shutil.which("shellcheck")
    if shellcheck is None and skip_missing:
        _skip("Skipping actionlint shellcheck integration: shellcheck not installed.")
    if files is not None:
        print("Running actionlint...")
    if shellcheck is not None:
        return _run(["actionlint", "-shellcheck", shellcheck, "-pyflakes=", *workflows], cwd=root)
    if not skip_missing and sys.platform != "win32":
        print(
            "ERROR: shellcheck is not installed; cannot lint workflow run blocks",
            file=sys.stderr,
        )
        return 1
    return _run(["actionlint", "-shellcheck=", "-pyflakes=", *workflows], cwd=root)


CHECKS = {
    "shell": check_shell,
    "zsh": check_zsh,
    "powershell": check_powershell,
    "python": check_python,
    "lua": check_lua,
    "qml": check_qml,
    "structured": check_structured,
    "workflows": check_workflows,
}


def _read_null_paths(path: Path) -> list[str]:
    raw = path.read_bytes()
    return [entry.decode("utf-8", errors="surrogateescape") for entry in raw.split(b"\0") if entry]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        default=os.environ.get("DIR") or str(DEFAULT_ROOT),
        help="Repository root directory",
    )
    parser.add_argument(
        "--config-root",
        default=None,
        help="Fallback repository root for linter config files",
    )
    parser.add_argument(
        "--files-from0",
        default=None,
        help="File containing NUL-delimited repository-relative paths to lint",
    )
    parser.add_argument(
        "--skip-missing",
        action="store_true",
        help="Skip with a notice instead of failing when an optional linter is not installed",
    )
    parser.add_argument("checks", nargs="+", choices=tuple(CHECKS))
    args = parser.parse_args(argv)
    root = Path(args.root).resolve()
    config_root = Path(args.config_root).resolve() if args.config_root else None
    files = _read_null_paths(Path(args.files_from0)) if args.files_from0 else None

    for name in args.checks:
        code = CHECKS[name](
            root,
            files=files,
            skip_missing=args.skip_missing,
            config_root=config_root,
        )
        if code != 0:
            return code
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
