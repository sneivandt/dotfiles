"""Regressions for shared linter discovery and failures."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
SHELLCHECK_SCRIPT = SCRIPTS_DIR / "shellcheck.sh"
PSSCRIPTANALYZER_SCRIPT = SCRIPTS_DIR / "psscriptanalyzer.ps1"


def _write_inputs(root: Path, cases: tuple[tuple[str, str, bool], ...]) -> list[str]:
    nested = root / "hooks" / "nested"
    nested.mkdir(parents=True, exist_ok=True)
    expected: list[str] = []
    for name, contents, accepted in cases:
        (nested / name).write_text(contents, encoding="utf-8")
        if accepted:
            expected.append(name)
    return sorted(expected)


def _recorded(log: Path) -> list[str]:
    if not log.is_file():
        return []
    return sorted(log.read_text(encoding="utf-8").splitlines())


class SharedLinterScriptTests(unittest.TestCase):
    @unittest.skipIf(sys.platform == "win32", "POSIX sh discovery test runs on Unix")
    def test_qml_discovery_preserves_paths_and_propagates_failures(self) -> None:
        script = SCRIPTS_DIR.parents[2] / "tests/desktop/quickshell/test-desktop-qml.sh"
        with tempfile.TemporaryDirectory(prefix="qml checkout ") as directory:
            root = Path(directory)
            source = root / "symlinks/config/quickshell"
            tests = root / "tests/desktop/quickshell/qml"
            linter = root / "bin/qmllint"
            for folder in (source, tests, linter.parent):
                folder.mkdir(parents=True)
            files = [source / "A [menu].qml", source / "data\nfile.js", tests / "tst_Menu.qml"]
            for path in files:
                path.touch()
            linter.write_text(
                '#!/bin/sh\nif [ "$1" = --help ]; then echo --only-explicit-categories; exit; fi\n'
                'for arg do case "$arg" in *.qml|*.js) printf "%s\\0" "$arg" ;; esac; done\n'
                'exit "$LINT_EXIT"\n',
                encoding="utf-8",
            )
            linter.chmod(0o755)

            def lint(*paths: Path, code: int = 0) -> subprocess.CompletedProcess[str]:
                return subprocess.run(
                    ["sh", script, "--lint-only", "--root", root, "--", *paths],
                    env={**os.environ, "QT_ROOT_DIR": str(root), "LINT_EXIT": str(code)},
                    capture_output=True,
                    text=True,
                )

            for selection in ([], files, files[:1], files[-1:]):
                with self.subTest(selection=selection):
                    result = lint(*selection)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertCountEqual(
                        result.stdout.split("\0")[:-1], map(str, selection or files)
                    )
            self.assertNotEqual(lint(code=1).returncode, 0)
            source.rename(root / "missing")
            self.assertNotEqual(lint().returncode, 0)

    @unittest.skipIf(sys.platform == "win32", "POSIX sh discovery test runs on Unix")
    def test_shared_shell_discovery_and_failures(self) -> None:
        with tempfile.TemporaryDirectory(prefix="dotfiles-shellcheck-") as tmp_str:
            tmp = Path(tmp_str)
            root = tmp / "root o'connor [literal]"
            expected = _write_inputs(
                root,
                (
                    ("plain.sh", "echo hi", True),
                    ("library.bash", "# shellcheck shell=bash\n", True),
                    ("space name.sh", "echo hi", True),
                    ("glob[name].sh", "echo hi", True),
                    ("sh", "#!/bin/sh -e\n", True),
                    ("bash", "#!/usr/local/bin/bash -x\n", True),
                    ("ksh", "#!/bin/ksh\n", True),
                    ("env", "#!/usr/bin/env -S dash -e\n", True),
                    ("exe", "#!/usr/bin/env.exe bash.exe\n", True),
                    ("tabs", "#!\t/usr/bin/env\tbash\n", True),
                    ("crlf", "#!/usr/bin/env bash\r\n", True),
                    ("no newline", "#!/bin/bash", True),
                    ("skip.zsh", "#!/bin/bash\n", False),
                    ("zsh", "#!/usr/bin/env zsh\n", False),
                    ("fish", "#!/bin/fish\n", False),
                    ("csh", "#!/bin/csh\n", False),
                    ("tcsh", "#!/bin/tcsh\n", False),
                    ("python", "#!/bin/python3\n", False),
                    ("suffix", "#!/bin/notbash\n", False),
                    ("env missing", "#!/usr/bin/env -S\n", False),
                    ("empty", "", False),
                    ("not first line", "\n#!/bin/bash\n", False),
                ),
            )
            recipe = root / "packages" / "recipe with spaces"
            (recipe / "src").mkdir(parents=True)
            (recipe / "PKGBUILD").write_text("# shellcheck shell=bash\n", encoding="utf-8")
            (recipe / "version.sh").write_text("generated pins", encoding="utf-8")
            (recipe / "src" / "ignored.sh").write_text("generated source", encoding="utf-8")
            expected = sorted([*expected, "PKGBUILD"])

            mock_bin = tmp / "bin"
            mock_bin.mkdir()
            mock_sc = mock_bin / "shellcheck"
            mock_sc.write_text(
                "#!/bin/sh\n"
                "set -eu\n"
                "for file do\n"
                '  case "$file" in --*) continue ;; esac\n'
                '  basename "$file" >> "$LINT_INPUT_LOG"\n'
                "done\n"
                'exit "$LINT_EXIT"\n',
                encoding="utf-8",
            )
            mock_sc.chmod(0o755)
            log = tmp / "inputs"
            env = {
                **os.environ,
                "PATH": f"{mock_bin}:{os.environ.get('PATH', '')}",
                "LINT_INPUT_LOG": str(log),
            }

            def run_root(exit_code: str) -> subprocess.CompletedProcess[str]:
                return subprocess.run(
                    ["sh", str(SHELLCHECK_SCRIPT), "--root", str(root)],
                    env={**env, "LINT_EXIT": exit_code},
                    text=True,
                    capture_output=True,
                    check=False,
                )

            ok = run_root("0")
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertEqual(_recorded(log), expected)

            log.unlink()
            selected = root / "hooks" / "nested" / "space name.sh"
            sel = subprocess.run(
                ["sh", str(SHELLCHECK_SCRIPT), str(selected)],
                env={**env, "LINT_EXIT": "0"},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(sel.returncode, 0, sel.stderr)
            self.assertEqual(_recorded(log), ["space name.sh"])

            self.assertNotEqual(run_root("1").returncode, 0, "linter findings must fail")

            (root / "hooks" / "broken").symlink_to("missing")
            self.assertNotEqual(run_root("0").returncode, 0, "broken inputs must fail discovery")
            ruff = subprocess.run(
                [sys.executable, "-B", SCRIPTS_DIR / "check_lint.py", "--root", root, "python"],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(ruff.returncode, 0)
            self.assertIn("cannot discover Ruff inputs", ruff.stderr)
            self.assertIn("broken", ruff.stderr)

            shutil.rmtree(root / "hooks")
            (root / "hooks").write_text("not a directory", encoding="utf-8")
            self.assertNotEqual(run_root("0").returncode, 0, "non-directory inputs must fail")

            (root / "hooks").unlink()
            shutil.rmtree(root / "packages")
            self.assertEqual(
                run_root("1").returncode,
                0,
                "empty discovery must not invoke the tool",
            )
            root.rmdir()
            self.assertNotEqual(run_root("0").returncode, 0, "a missing root is not an empty tree")

    def test_shared_powershell_discovery_and_failures(self) -> None:
        if shutil.which("pwsh") is None:
            self.skipTest("pwsh not installed")
        with tempfile.TemporaryDirectory(prefix="dotfiles-pssa-") as tmp_str:
            tmp = Path(tmp_str)
            root = tmp / "root o'connor [literal]"
            expected = _write_inputs(
                root,
                (
                    ("space name.ps1", "Write-Host hi", True),
                    ("glob[name].psm1", "function Test {}", True),
                    ("manifest.psd1", "@{}", True),
                    ("pwsh", "#!/usr/bin/env -S pwsh -NoProfile\n", True),
                    ("powershell", "#!/usr/bin/powershell.exe\n", True),
                    ("tabs", "#!\t/usr/bin/env.exe\tpwsh.exe\n", True),
                    ("no newline", "#!/usr/bin/pwsh", True),
                    ("shell", "#!/bin/sh\n", False),
                    ("suffix", "#!/bin/notpwsh\n", False),
                    ("empty", "", False),
                    ("not first line", "\n#!/usr/bin/pwsh\n", False),
                ),
            )
            modules = tmp / "modules"
            module = modules / "PSScriptAnalyzer"
            module.mkdir(parents=True)
            (module / "PSScriptAnalyzer.psm1").write_text(
                "function Invoke-ScriptAnalyzer {\n"
                "    param([string]$Path, [string[]]$Severity)\n"
                "    if (($Severity -join ',') -ne 'Warning,Error') { throw 'wrong severity' }\n"
                '    [IO.File]::AppendAllText($env:LINT_INPUT_LOG, [IO.Path]::GetFileName($Path) + "`n")\n'
                "    if ($env:LINT_EXIT -eq '1') { 'fixture finding' }\n"
                "    if ($env:LINT_EXIT -eq '2') { throw 'fixture analyzer failure' }\n"
                "}\n"
                "Export-ModuleMember -Function Invoke-ScriptAnalyzer\n",
                encoding="utf-8",
            )

            log_all = tmp / "inputs-all"
            log_selected = tmp / "inputs-selected"
            log_other = tmp / "inputs-other"
            selected = root / "hooks" / "nested" / "space name.ps1"
            hooks = root / "hooks"

            def ps(path: Path) -> str:
                return str(path).replace("'", "''")

            driver = (
                f"$env:PSModulePath = '{ps(modules)}' + [IO.Path]::PathSeparator + (Join-Path $PSHOME 'Modules')\n"
                "function Invoke-Case([string]$Name, [scriptblock]$Body) {\n"
                "    $global:LASTEXITCODE = 0\n"
                "    $failed = $false\n"
                "    try {\n"
                "        $null = & $Body\n"
                "        if ($LASTEXITCODE -ne 0) { $failed = $true }\n"
                "    } catch {\n"
                "        $failed = $true\n"
                "    }\n"
                "    \"$Name=$(if ($failed) { 'fail' } else { 'ok' })\"\n"
                "}\n"
                f"Invoke-Case 'ok' {{ $env:LINT_INPUT_LOG = '{ps(log_all)}'; $env:LINT_EXIT = '0'; & '{ps(PSSCRIPTANALYZER_SCRIPT)}' -Root '{ps(root)}' }}\n"
                f"Invoke-Case 'explicit' {{ $env:LINT_INPUT_LOG = '{ps(log_selected)}'; $env:LINT_EXIT = '0'; & '{ps(PSSCRIPTANALYZER_SCRIPT)}' '{ps(selected)}' }}\n"
                f"Invoke-Case 'finding' {{ $env:LINT_INPUT_LOG = '{ps(log_other)}'; $env:LINT_EXIT = '1'; & '{ps(PSSCRIPTANALYZER_SCRIPT)}' -Root '{ps(root)}' }}\n"
                f"Invoke-Case 'throw' {{ $env:LINT_INPUT_LOG = '{ps(log_other)}'; $env:LINT_EXIT = '2'; & '{ps(PSSCRIPTANALYZER_SCRIPT)}' -Root '{ps(root)}' }}\n"
                "Remove-Module PSScriptAnalyzer -ErrorAction SilentlyContinue\n"
                f"Remove-Item -LiteralPath '{ps(module)}' -Recurse -Force\n"
                f"Invoke-Case 'missing_module' {{ $env:LINT_EXIT = '0'; & '{ps(PSSCRIPTANALYZER_SCRIPT)}' -Root '{ps(root)}' }}\n"
                f"Remove-Item -LiteralPath '{ps(hooks)}' -Recurse -Force\n"
                f"Set-Content -LiteralPath '{ps(hooks)}' -Value 'not a directory'\n"
                f"Invoke-Case 'invalid_dir' {{ $env:LINT_EXIT = '0'; & '{ps(PSSCRIPTANALYZER_SCRIPT)}' -Root '{ps(root)}' }}\n"
                f"Remove-Item -LiteralPath '{ps(hooks)}' -Force\n"
                f"Invoke-Case 'empty' {{ $env:LINT_EXIT = '1'; & '{ps(PSSCRIPTANALYZER_SCRIPT)}' -Root '{ps(root)}' }}\n"
            )
            res = subprocess.run(
                ["pwsh", "-NoProfile", "-Command", driver],
                env={**os.environ, "PSModulePath": str(modules)},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(res.returncode, 0, f"stdout:\n{res.stdout}\nstderr:\n{res.stderr}")
            self.assertEqual(
                res.stdout.splitlines(),
                [
                    "ok=ok",
                    "explicit=ok",
                    "finding=fail",
                    "throw=fail",
                    "missing_module=fail",
                    "invalid_dir=fail",
                    "empty=ok",
                ],
                res.stdout,
            )
            self.assertEqual(_recorded(log_all), expected)
            self.assertEqual(_recorded(log_selected), ["space name.ps1"])

    @unittest.skipIf(sys.platform == "win32", "Zsh syntax check runs on Unix")
    def test_zsh_syntax_check_and_workflow_shellcheck_flag(self) -> None:
        check_lint = SCRIPTS_DIR / "check_lint.py"
        if shutil.which("zsh") is not None:
            with tempfile.TemporaryDirectory(prefix="dotfiles-zsh-") as tmp_str:
                root = Path(tmp_str)
                (root / "symlinks" / "config" / "zsh" / "functions").mkdir(parents=True)
                (root / "symlinks" / "zshrc").write_text("print -r -- ok\n", encoding="utf-8")
                (root / "symlinks" / "config" / "zsh" / "functions" / "demo").write_text(
                    "#!/usr/bin/env zsh\nlocal x=1\n", encoding="utf-8"
                )
                ok = subprocess.run(
                    [sys.executable, "-B", str(check_lint), "--root", str(root), "zsh"],
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)

                (root / "symlinks" / "config" / "zsh" / "broken.zsh").write_text(
                    "if true; then\n", encoding="utf-8"
                )
                bad = subprocess.run(
                    [sys.executable, "-B", str(check_lint), "--root", str(root), "zsh"],
                    text=True,
                    capture_output=True,
                    check=False,
                )
                self.assertNotEqual(bad.returncode, 0)

        with tempfile.TemporaryDirectory(prefix="dotfiles-wf-") as tmp_str:
            tmp = Path(tmp_str)
            root = tmp / "repo"
            (root / ".github" / "workflows").mkdir(parents=True)
            (root / ".github" / "workflows" / "ci.yml").write_text("name: CI\n", encoding="utf-8")
            (root / ".github" / "workflows" / "extra.yaml").write_text(
                "name: Extra\n", encoding="utf-8"
            )
            mock_bin = tmp / "bin"
            mock_bin.mkdir()
            log = tmp / "actionlint.args"
            mock_actionlint = mock_bin / "actionlint"
            mock_actionlint.write_text(
                '#!/bin/sh\nprintf "%s\\n" "$@" > "$ACTIONLINT_ARGS_LOG"\n',
                encoding="utf-8",
            )
            mock_actionlint.chmod(0o755)

            # Without shellcheck on PATH, Unix workflow lint must fail closed.
            missing = subprocess.run(
                [sys.executable, "-B", str(check_lint), "--root", str(root), "workflows"],
                env={**os.environ, "PATH": str(mock_bin), "ACTIONLINT_ARGS_LOG": str(log)},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("shellcheck is not installed", missing.stderr)

            # With shellcheck on PATH, actionlint must receive -shellcheck <path>.
            mock_sc = mock_bin / "shellcheck"
            mock_sc.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            mock_sc.chmod(0o755)
            present = subprocess.run(
                [sys.executable, "-B", str(check_lint), "--root", str(root), "workflows"],
                env={**os.environ, "PATH": str(mock_bin), "ACTIONLINT_ARGS_LOG": str(log)},
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(present.returncode, 0, present.stdout + present.stderr)
            argv = log.read_text(encoding="utf-8").splitlines()
            self.assertIn("-shellcheck", argv)
            self.assertIn(str(mock_sc), argv)
            self.assertNotIn("-shellcheck=", argv)
            self.assertIn(str(root / ".github" / "workflows" / "ci.yml"), argv)
            self.assertIn(str(root / ".github" / "workflows" / "extra.yaml"), argv)
