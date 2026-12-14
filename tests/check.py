#!/usr/bin/env python3
"""Canonical cross-platform local verification and test entry point.

Runs the repository's lint, validation, and host-safe isolated test suites from
one command. Every stage is optional-tool aware: if a stage's required tool is
not installed it is reported as SKIP rather than failing (unless --strict or
DOTFILES_CHECK_STRICT=1 is set).

Usage:
  python3 -B tests/check.py                 # run default core checks
  python3 -B tests/check.py --tests         # run all host-safe isolated test suites
  python3 -B tests/check.py --lint          # run all static-analysis checks
  python3 -B tests/check.py fmt clippy      # run named stages
  python3 -B tests/check.py test --filter engine::access::  # focused Rust unit tests
  python3 -B tests/check.py --all           # include all opt-in stages
  python3 -B tests/check.py --list          # list available stages
"""

import argparse
from collections.abc import Callable
from functools import partial
import importlib.util
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

import tomllib

sys.dont_write_bytecode = True
os.environ.setdefault("PYTHONDONTWRITEBYTECODE", "1")


def _load_ci_metadata():
    """Use the same stage selection as CI, even in isolated checkouts."""
    path = Path(__file__).resolve().parents[1] / ".github/workflows/scripts/ci_metadata.py"
    spec = importlib.util.spec_from_file_location("ci_metadata", path)
    if spec is None or spec.loader is None or not path.is_file():
        raise SystemExit(f"Cannot load check stages from {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


_META = _load_ci_metadata()
CARGO_PROFILE = _META.CARGO_PROFILE


class Console:
    def __init__(self) -> None:
        color = sys.stdout.isatty() and not os.environ.get("NO_COLOR")
        self.red = "\033[31m" if color else ""
        self.green = "\033[32m" if color else ""
        self.yellow = "\033[33m" if color else ""
        self.blue = "\033[34m" if color else ""
        self.dim = "\033[2m" if color else ""
        self.off = "\033[0m" if color else ""

    def heading(self, text: str) -> None:
        print(f"\n{self.blue}== {text} =={self.off}", flush=True)

    def note(self, text: str) -> None:
        print(f"{self.dim}{text}{self.off}", flush=True)


class Runner:
    def __init__(self, repo_root: Path, console: Console, *, strict: bool = False) -> None:
        self.repo_root = repo_root
        self.cli_root = repo_root / "cli"
        self.manifest = self.cli_root / "Cargo.toml"
        self.scripts_dir = repo_root / ".github/workflows/scripts"
        self.console = console
        self.strict = strict

    @staticmethod
    def have(tool: str) -> bool:
        return shutil.which(tool) is not None

    def require_tools(
        self,
        required: tuple[str, ...] = (),
        *,
        alternatives: tuple[tuple[str, ...], ...] = (),
    ) -> bool:
        for tool in required:
            if not self.have(tool):
                self.console.note(f"{tool} not installed; skipping")
                return False
        for group in alternatives:
            if not any(self.have(tool) for tool in group):
                self.console.note(f"{' or '.join(group)} not installed; skipping")
                return False
        return True

    def run_cmd(
        self,
        argv: list[str],
        *,
        cwd: Path | None = None,
        env: dict[str, str] | None = None,
    ) -> str:
        run_env = (os.environ if env is None else env).copy()
        run_env.setdefault("PYTHONDONTWRITEBYTECODE", "1")
        if self.strict:
            run_env["DOTFILES_CHECK_STRICT"] = "1"
        try:
            result = subprocess.run(argv, cwd=cwd or self.cli_root, env=run_env, check=False)
        except OSError as error:
            self.console.note(f"Cannot run {argv[0]}: {error}")
            return "FAIL"
        return "pass" if result.returncode == 0 else "FAIL"

    def run_sequence(
        self,
        commands: list[tuple[list[str], Path | None]],
        *,
        env: dict[str, str] | None = None,
    ) -> str:
        for argv, cwd in commands:
            if self.run_cmd(argv, cwd=cwd, env=env) != "pass":
                return "FAIL"
        return "pass"

    def check_pinned_toolchain(self) -> bool:
        toolchain_file = self.cli_root / "rust-toolchain.toml"
        try:
            with toolchain_file.open("rb") as stream:
                expected = tomllib.load(stream).get("toolchain", {}).get("channel")
        except (OSError, tomllib.TOMLDecodeError):
            expected = None
        if not isinstance(expected, str) or not expected:
            print(
                f"Cannot read pinned Rust version from {toolchain_file}",
                file=sys.stderr,
                flush=True,
            )
            return False
        if not self.have("rustc"):
            print("rustc not installed", file=sys.stderr, flush=True)
            return False
        try:
            result = subprocess.run(
                ["rustc", "--version"],
                cwd=self.cli_root,
                capture_output=True,
                text=True,
                check=False,
            )
        except OSError as error:
            print(f"Cannot run rustc: {error}", file=sys.stderr, flush=True)
            return False
        actual = result.stdout.strip()
        if result.returncode != 0 or not actual.startswith(f"rustc {expected} "):
            print(
                f"Pinned Rust {expected} required; PATH selected {actual}.",
                file=sys.stderr,
                flush=True,
            )
            print(
                "Select the pinned toolchain as described in "
                "docs/content/development/contributing.md#selecting-the-pinned-toolchain.",
                file=sys.stderr,
                flush=True,
            )
            return False
        return True

    def cargo_stage(self, args: list[str], *, env: dict[str, str] | None = None) -> str:
        if not self.have("cargo"):
            self.console.note("cargo not installed; skipping")
            return "skip"
        if not self.check_pinned_toolchain():
            return "FAIL"
        return self.run_cmd(["cargo", *args], cwd=self.cli_root, env=env)

    def cargo_subcommand_available(self, name: str) -> bool:
        try:
            result = subprocess.run(
                ["cargo", name, "--version"],
                cwd=self.cli_root,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
        except OSError:
            return False
        return result.returncode == 0

    def stage_fmt(self) -> str:
        return self.cargo_stage(["fmt", "--check", "--manifest-path", str(self.manifest)])

    def stage_clippy(self) -> str:
        return self.cargo_stage(
            [
                "clippy",
                "--locked",
                "--profile",
                CARGO_PROFILE,
                "--manifest-path",
                str(self.manifest),
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ]
        )

    def stage_test(self, test_filter: str | None = None, test_target: str | None = None) -> str:
        args = [
            "test",
            "--locked",
            "--profile",
            CARGO_PROFILE,
            "--manifest-path",
            str(self.manifest),
        ]
        if test_filter is None:
            return self.cargo_stage(args)
        if not self.check_pinned_toolchain():
            return "FAIL"
        target = ["--test", test_target] if test_target else ["--lib"]
        try:
            result = subprocess.run(
                ["cargo", *args, *target, "--", "--format=pretty", "--color=never", test_filter],
                cwd=self.cli_root,
                env=os.environ | {"DOTFILES_CHECK_STRICT": "1"} if self.strict else None,
                stdout=subprocess.PIPE,
                text=True,
                errors="replace",
                check=False,
            )
        except OSError as error:
            self.console.note(f"Cannot run cargo: {error}")
            return "FAIL"
        print(result.stdout, end="", flush=True)
        if result.returncode:
            return "FAIL"
        if not re.search(r"^test result: ok\. [1-9][0-9]* passed;", result.stdout, re.MULTILINE):
            self.console.note(
                f"No Rust tests ran for filter {test_filter!r} in {test_target or 'lib'}."
            )
            return "FAIL"
        return "pass"

    def stage_rustdoc(self) -> str:
        env = os.environ | {"RUSTDOCFLAGS": "-D warnings"}
        return self.cargo_stage(
            [
                "doc",
                "--locked",
                "--profile",
                CARGO_PROFILE,
                "--manifest-path",
                str(self.manifest),
                "--no-deps",
                "--document-private-items",
            ],
            env=env,
        )

    def stage_config(self) -> str:
        return self.cargo_stage(
            [
                "run",
                "--locked",
                "--profile",
                CARGO_PROFILE,
                "--manifest-path",
                str(self.manifest),
                "--",
                "check",
                "--root",
                str(self.repo_root),
                "--profile",
                "desktop",
                "--only",
                "diagnostics,symlink-sources,config-files",
            ]
        )

    def stage_docs(self) -> str:
        if sys.platform == "win32":
            if not self.have("npm.cmd"):
                self.console.note("npm.cmd not installed; skipping")
                return "skip"
            if not self.have("cargo"):
                self.console.note("cargo not installed; running links and site checks only")
                return self.run_cmd(
                    [sys.executable, "-B", str(self.repo_root / "docs/check.py")],
                    cwd=self.repo_root,
                )
        if self.have("cargo") and not self.check_pinned_toolchain():
            return "FAIL"
        return self.run_cmd(
            [
                sys.executable,
                "-B",
                str(self.scripts_dir / "check_docs.py"),
                "--root",
                str(self.repo_root),
                "links",
                "contracts",
                "site",
            ],
            cwd=self.repo_root,
        )

    def stage_ci(self) -> str:
        if sys.platform == "win32":
            ci_tests = self.scripts_dir / "ci_changes_tests"
            status = self.run_sequence(
                [
                    (
                        [sys.executable, "-B", str(self.scripts_dir / "check-ci-contract.py")],
                        self.cli_root,
                    ),
                    (
                        [
                            sys.executable,
                            "-B",
                            "-m",
                            "unittest",
                            "discover",
                            "-s",
                            str(ci_tests),
                            "-p",
                            "test_classification.py",
                        ],
                        self.scripts_dir,
                    ),
                    (
                        [
                            sys.executable,
                            "-B",
                            "-m",
                            "unittest",
                            "discover",
                            "-s",
                            str(ci_tests),
                            "-p",
                            "test_gate.py",
                        ],
                        self.scripts_dir,
                    ),
                ]
            )
        else:
            status = self.run_sequence(
                [
                    (
                        [sys.executable, "-B", str(self.scripts_dir / "check-ci-contract.py")],
                        self.cli_root,
                    ),
                    (
                        [sys.executable, "-B", str(self.scripts_dir / "test_ci_changes.py")],
                        self.cli_root,
                    ),
                ]
            )
        if status != "pass":
            return "FAIL"
        if not self.have("actionlint"):
            self.console.note("actionlint not installed; workflow lint skipped")
            return "skip"
        if sys.platform != "win32" and not self.have("shellcheck"):
            self.console.note("shellcheck not installed; workflow lint skipped")
            return "skip"
        return self.run_cmd(
            [
                sys.executable,
                "-B",
                str(self.scripts_dir / "check_lint.py"),
                "--root",
                str(self.repo_root),
                "workflows",
            ],
            cwd=self.repo_root,
        )

    def _run_lint(self, check_name: str, *, required_tools: tuple[str, ...] = ()) -> str:
        for tool in required_tools:
            if not self.have(tool):
                self.console.note(f"{tool} not installed; skipping")
                return "skip"
        return self.run_cmd(
            [
                sys.executable,
                "-B",
                str(self.scripts_dir / "check_lint.py"),
                "--root",
                str(self.repo_root),
                check_name,
            ],
            cwd=self.repo_root,
        )

    def stage_shell(self) -> str:
        return self._run_lint("shell", required_tools=("shellcheck", "sh"))

    def stage_zsh(self) -> str:
        return self._run_lint("zsh", required_tools=("zsh",))

    def stage_powershell(self) -> str:
        if not self.have("pwsh"):
            self.console.note("pwsh not installed; skipping")
            return "skip"
        if sys.platform == "win32":
            probe = subprocess.run(
                [
                    "pwsh",
                    "-NoProfile",
                    "-Command",
                    "if (Get-Module -ListAvailable -Name PSScriptAnalyzer) { exit 0 } else { exit 1 }",
                ],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
            if probe.returncode != 0:
                self.console.note(
                    "PSScriptAnalyzer not installed; skipping "
                    "(Install-Module PSScriptAnalyzer -Scope CurrentUser)"
                )
                return "skip"
        return self._run_lint("powershell")

    def stage_python(self) -> str:
        return self._run_lint("python", required_tools=("ruff",))

    def stage_lua(self) -> str:
        return self._run_lint("lua", required_tools=("luacheck",))

    def stage_qmllint(self) -> str:
        if not _META.has_qt6_qmllint():
            self.console.note("Qt 6 qmllint not installed; skipping")
            return "skip"
        return self._run_lint("qml")

    def stage_structured(self) -> str:
        return self._run_lint("structured")

    def stage_audit(self) -> str:
        if not self.have("cargo"):
            self.console.note("cargo not installed; skipping")
            return "skip"
        if not self.cargo_subcommand_available("audit"):
            self.console.note("cargo-audit not installed; skipping (cargo install cargo-audit)")
            return "skip"
        return self.run_cmd(
            ["cargo", "audit", "--file", str(self.cli_root / "Cargo.lock")],
            cwd=self.cli_root,
        )

    def stage_deny(self) -> str:
        if not self.have("cargo"):
            self.console.note("cargo not installed; skipping")
            return "skip"
        if not self.cargo_subcommand_available("deny"):
            self.console.note("cargo-deny not installed; skipping (cargo install cargo-deny)")
            return "skip"
        return self.run_cmd(
            ["cargo", "deny", "--manifest-path", str(self.manifest), "check", "all"],
            cwd=self.cli_root,
        )

    def stage_qml(self) -> str:
        qt_root = os.environ.get("QT_ROOT_DIR")
        candidates = [
            Path(qt_root) / "bin/qmltestrunner" if qt_root else None,
            Path("/usr/lib/qt6/bin/qmltestrunner"),
        ]
        has_runner = self.have("qmltestrunner") or any(
            candidate is not None and candidate.is_file() and os.access(candidate, os.X_OK)
            for candidate in candidates
        )
        if not has_runner:
            self.console.note("Qt Quick Test not installed; skipping (requires Qt >= 6.8)")
            return "skip"
        return self.run_cmd(
            ["sh", str(self.repo_root / "tests/desktop/quickshell/test-desktop-qml.sh")],
            cwd=self.cli_root,
        )

    def stage_msrv(self) -> str:
        if not self.have("rustup"):
            self.console.note("rustup not installed; skipping")
            return "skip"
        try:
            with self.manifest.open("rb") as stream:
                msrv = tomllib.load(stream).get("package", {}).get("rust-version")
        except (OSError, tomllib.TOMLDecodeError):
            msrv = None
        if not isinstance(msrv, str) or not msrv:
            self.console.note(f"no rust-version in {self.manifest}; skipping")
            return "skip"
        self.console.note(f"MSRV from Cargo.toml: {msrv}")
        env = os.environ | {"RUSTUP_AUTO_INSTALL": "0"}
        try:
            probe = subprocess.run(
                ["rustup", "run", msrv, "cargo", "--version"],
                cwd=self.cli_root,
                env=env,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
        except OSError as error:
            self.console.note(f"Cannot run rustup: {error}")
            return "FAIL"
        if probe.returncode != 0:
            self.console.note(
                f"MSRV toolchain {msrv} not installed; skipping "
                f"(rustup toolchain install {msrv} --profile minimal)"
            )
            return "skip"
        return self.run_cmd(
            [
                "rustup",
                "run",
                msrv,
                "cargo",
                "check",
                "--locked",
                "--profile",
                CARGO_PROFILE,
                "--manifest-path",
                str(self.manifest),
                "--all-targets",
            ],
            cwd=self.cli_root,
            env=env,
        )

    def stage_hooks(self) -> str:
        if not self.require_tools(("sh", "git")):
            return "skip"
        return self.run_sequence(
            [
                (
                    [sys.executable, "-B", str(self.repo_root / "tests/hooks/test_git_hooks.py")],
                    self.repo_root,
                ),
                (
                    [sys.executable, "-B", str(self.repo_root / "tests/hooks/test_maintenance.py")],
                    self.repo_root,
                ),
            ]
        )

    def stage_hook_inputs(self) -> str:
        if not self.require_tools(("sh", "git")):
            return "skip"
        return self.run_cmd(
            [sys.executable, "-B", str(self.repo_root / "tests/hooks/test_hook_inputs.py")],
            cwd=self.repo_root,
        )

    def stage_wrapper(self) -> str:
        if sys.platform == "win32" and not self.have("pwsh"):
            self.console.note("pwsh not installed; skipping")
            return "skip"
        commands: list[tuple[list[str], Path | None]] = [
            (
                [sys.executable, "-B", str(self.repo_root / "tests/wrapper/test_parity.py")],
                self.repo_root,
            ),
        ]
        if sys.platform == "win32":
            commands.append(
                (
                    [
                        "pwsh",
                        "-NoProfile",
                        "-Command",
                        ". ./tests/wrapper/Test-ShellWrapper.ps1; "
                        "if (-not (Test-IsolatedWrapperPath)) { exit 1 }; "
                        "if (-not (Test-CargoArtifactPath)) { exit 1 }",
                    ],
                    self.repo_root,
                )
            )
        else:
            commands.append(
                (
                    [
                        sys.executable,
                        "-B",
                        str(self.repo_root / "tests/wrapper/test_shell_wrapper_linux.py"),
                        "--isolated",
                    ],
                    self.repo_root,
                )
            )
        return self.run_sequence(commands)

    def stage_prompt(self) -> str:
        if not self.have("pwsh"):
            self.console.note("pwsh not installed; skipping")
            return "skip"
        return self.run_cmd(
            ["pwsh", "-NoProfile", "-File", str(self.repo_root / "tests/shell/Test-Prompt.ps1")],
            cwd=self.repo_root,
        )

    def stage_shell_config(self) -> str:
        if not self.require_tools(
            ("bash", "zsh", "fzf", "zstd", "tmux"),
            alternatives=(("bat", "batcat"),),
        ):
            return "skip"
        return self.run_cmd(
            [sys.executable, "-B", str(self.repo_root / "tests/shell/test_shell_config.py")],
            cwd=self.repo_root,
        )

    def stage_vim_config(self) -> str:
        if not self.require_tools(("vim", "nvim")):
            return "skip"
        return self.run_cmd(
            [sys.executable, "-B", str(self.repo_root / "tests/vim/test_vim_config.py")],
            cwd=self.repo_root,
        )

    def stage_desktop_hypr(self) -> str:
        if not self.require_tools(("bash", "jq", "gio"), alternatives=(("lua", "lua5.4"),)):
            return "skip"
        return self.run_cmd(
            [
                sys.executable,
                "-B",
                str(self.repo_root / "tests/runner.py"),
                "tests/desktop/hypr",
            ],
            cwd=self.repo_root,
        )

    def stage_desktop_python(self) -> str:
        return self.run_cmd(
            [
                sys.executable,
                "-B",
                str(self.repo_root / "tests/runner.py"),
                "tests/desktop/quickshell/python",
            ],
            cwd=self.repo_root,
        )

    def stage_map(self) -> dict[str, Callable[[], str]]:
        return {
            "fmt": self.stage_fmt,
            "clippy": self.stage_clippy,
            "test": self.stage_test,
            "rustdoc": self.stage_rustdoc,
            "config": self.stage_config,
            "docs": self.stage_docs,
            "ci": self.stage_ci,
            "shell": self.stage_shell,
            "zsh": self.stage_zsh,
            "powershell": self.stage_powershell,
            "python": self.stage_python,
            "lua": self.stage_lua,
            "qmllint": self.stage_qmllint,
            "structured": self.stage_structured,
            "audit": self.stage_audit,
            "deny": self.stage_deny,
            "msrv": self.stage_msrv,
            "qml": self.stage_qml,
            "hooks": self.stage_hooks,
            "hook-inputs": self.stage_hook_inputs,
            "wrapper": self.stage_wrapper,
            "prompt": self.stage_prompt,
            "shell-config": self.stage_shell_config,
            "vim-config": self.stage_vim_config,
            "desktop-hypr": self.stage_desktop_hypr,
            "desktop-python": self.stage_desktop_python,
        }


def usage(default_stages: tuple[str, ...], optional_stages: tuple[str, ...]) -> str:
    groups = _META.platform_check_groups()
    return (
        "Usage: python3 -B tests/check.py [--strict] [--tests | --lint | --all | --list | STAGE...]\n"
        "       python3 -B tests/check.py test --filter NAME [--test-target TARGET]\n\n"
        f"Stages (default): {' '.join(default_stages)}\n"
        f"Stages (opt-in):  {' '.join(optional_stages)}\n\n"
        "Groups:\n"
        f"  --tests   Run host-safe isolated tests: {' '.join(groups['--tests'])}\n"
        f"  --lint    Run static-analysis checks:   {' '.join(groups['--lint'])}\n"
        "  --all     Run every stage, including opt-in stages.\n\n"
        "Options:\n"
        "  --filter  Run matching Rust library tests; fail if none run.\n"
        "  --test-target  Select a Cargo integration test binary instead of the library.\n"
        "  --strict  Fail if any requested stage is skipped.\n"
        "  --list    List available stages and exit.\n"
        "  -h        Show this help and exit.\n"
    )


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    default_stages, optional_stages = _META.platform_check_stages()
    groups = _META.platform_check_groups()
    known = default_stages + optional_stages
    console = Console()
    strict = os.environ.get("DOTFILES_CHECK_STRICT") == "1"

    filtered: list[str] = []
    for arg in args:
        if arg == "--strict":
            strict = True
        else:
            filtered.append(arg)

    if filtered and filtered[0] in {"-h", "--help"}:
        print(usage(default_stages, optional_stages), end="")
        return 0
    if len(filtered) > 1 and filtered[0] in {"--list", "--all", *groups}:
        print(f"{filtered[0]} cannot be combined with other selectors.", file=sys.stderr)
        print(usage(default_stages, optional_stages), end="", file=sys.stderr)
        return 2
    if filtered and filtered[0] == "--list":
        for stage in known:
            print(stage)
        return 0
    focus = None
    if filtered[:1] == ["test"] and any(arg.startswith("-") for arg in filtered[1:]):
        parser = argparse.ArgumentParser(prog="tests/check.py test", allow_abbrev=False)
        parser.add_argument("--filter", required=True)
        parser.add_argument("--test-target")
        focus = parser.parse_args(filtered[1:])
        if not focus.filter.strip() or focus.filter.startswith("-"):
            parser.error("--filter requires a nonempty test name, not an option")
        if focus.test_target is not None and not re.fullmatch(r"[\w-]+", focus.test_target):
            parser.error("--test-target requires a single test binary name")
        selected = ["test"]
    elif filtered and filtered[0] == "--all":
        selected = list(known)
    elif filtered and filtered[0] in groups:
        selected = list(groups[filtered[0]])
    elif filtered:
        selected = filtered
    else:
        selected = list(default_stages)

    if not selected:
        print("No check stages selected.", file=sys.stderr)
        return 1

    for stage in selected:
        if stage not in known:
            print(f"{console.red}Unknown stage: {stage}{console.off}\n", file=sys.stderr)
            print(usage(default_stages, optional_stages), end="", file=sys.stderr)
            return 2

    repo_root = Path(__file__).resolve().parents[1]
    runner = Runner(repo_root, console, strict=strict)
    actions = runner.stage_map()
    if focus is not None:
        actions["test"] = partial(runner.stage_test, focus.filter, focus.test_target)

    results: list[tuple[str, str]] = []
    failed = False
    skipped = False

    for stage in selected:
        console.heading(stage)
        status = actions[stage]()
        results.append((stage, status))
        if status == "skip":
            skipped = True
            if strict:
                failed = True
        elif status != "pass":
            failed = True

    print(f"\n{console.blue}== summary =={console.off}")
    for name, status in results:
        if status == "pass":
            print(f"  {console.green}PASS{console.off} {name}")
        elif status == "skip":
            print(f"  {console.yellow}SKIP{console.off} {name}")
        else:
            print(f"  {console.red}FAIL{console.off} {name}")

    if failed:
        print(f"\n{console.red}Checks failed.{console.off}", file=sys.stderr)
        return 1
    if skipped:
        print(
            f"\n{console.yellow}Checks completed with skips; coverage is incomplete.{console.off}"
        )
    else:
        print(f"\n{console.green}All requested checks passed.{console.off}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
