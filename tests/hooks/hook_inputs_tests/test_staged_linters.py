"""Staged linter selection and analyzer overrides."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import tempfile
import unittest

from .helpers import REPO_ROOT, init_fixture_repository, run, write_executable


class StagedLinterTests(unittest.TestCase):
    def test_staged_python_and_lua_guards(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo"
            (repo / ".github" / "linters").mkdir(parents=True)
            (repo / "scripts").mkdir(parents=True)

            write_executable(
                mock_bin / "ruff",
                "#!/bin/sh\n"
                "set -eu\n"
                "mode=$1\n"
                "shift\n"
                'if [ "$mode" = format ]; then\n'
                '  [ "$1" = --check ]\n'
                "  shift\n"
                'elif [ "$mode" != check ]; then\n'
                "  exit 2\n"
                "fi\n"
                "seen_config=0\n"
                'while [ "$#" -gt 0 ]; do\n'
                '  case "$1" in\n'
                '    --config) shift; [ -f "$1" ]; seen_config=1; shift ;;\n'
                "    --) shift; break ;;\n"
                "    *) break ;;\n"
                "  esac\n"
                "done\n"
                '[ "$seen_config" -eq 1 ]\n'
                'for file do [ "$(cat "$file")" = valid-staged ]; done\n'
                'printf "ruff-%s\\n" "$mode" >> "$HOOK_INPUT_LOG"\n',
            )
            write_executable(
                mock_bin / "luacheck",
                "#!/bin/sh\n"
                "set -eu\n"
                "seen_config=0\n"
                'while [ "$#" -gt 0 ]; do\n'
                '  case "$1" in\n'
                '    --config) shift; [ -f "$1" ]; seen_config=1; shift ;;\n'
                "    --) shift; break ;;\n"
                "    *) break ;;\n"
                "  esac\n"
                "done\n"
                '[ "$seen_config" -eq 1 ]\n'
                'for file do [ "$(cat "$file")" = valid-staged ]; done\n'
                'printf "luacheck\\n" >> "$HOOK_INPUT_LOG"\n',
            )

            log_file = fixture / "checks.log"
            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)

            (repo / ".github" / "linters" / "ruff.toml").write_text(
                "line-length = 100\n", encoding="utf-8"
            )
            (repo / ".github" / "linters" / "luacheckrc").write_text(
                'std = "lua54"\n', encoding="utf-8"
            )
            py_file = repo / "scripts" / "check tool.py"
            lua_file = repo / "-leading.lua"
            py_file.write_text("valid-staged\n", encoding="utf-8")
            lua_file.write_text("valid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(
                    [
                        "git",
                        "add",
                        "--",
                        ".github/linters",
                        "scripts/check tool.py",
                        "-leading.lua",
                    ],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )
            py_file.write_text("invalid-unstaged\n", encoding="utf-8")
            lua_file.write_text("invalid-unstaged\n", encoding="utf-8")

            check_guards = str(REPO_ROOT / "hooks" / "check-ci-guards.sh")
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(),
                ["ruff-check", "ruff-format", "luacheck"],
            )

            py_file.write_text("invalid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(["git", "add", "--", "scripts/check tool.py"], cwd=repo, env=env).returncode, 0
            )
            py_file.write_text("valid-staged\n", encoding="utf-8")
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("Ruff reported Python lint issues", res.stdout + res.stderr)
            self.assertEqual(
                run(["git", "add", "--", "scripts/check tool.py"], cwd=repo, env=env).returncode, 0
            )

            lua_file.write_text("invalid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(["git", "add", "--", "-leading.lua"], cwd=repo, env=env).returncode, 0
            )
            lua_file.write_text("valid-staged\n", encoding="utf-8")
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("Luacheck reported Lua lint issues", res.stdout + res.stderr)
            self.assertEqual(
                run(["git", "add", "--", "-leading.lua"], cwd=repo, env=env).returncode, 0
            )

            self.assertEqual(
                run(
                    [
                        "git",
                        "-c",
                        "user.name=Fixture",
                        "-c",
                        "user.email=fixture@test.local",
                        "-c",
                        "core.hooksPath=/dev/null",
                        "commit",
                        "-qm",
                        "baseline",
                    ],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )
            self.assertEqual(
                run(
                    ["git", "rm", "-q", "--", "scripts/check tool.py", "-leading.lua"],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )
            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(log_file.read_text(encoding="utf-8"), "")

    def test_staged_qml_guards(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            qt_root = fixture / "qt-root"
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo"
            (repo / "cli").mkdir(parents=True)
            (repo / "symlinks" / "config" / "quickshell" / "bar").mkdir(parents=True)
            (repo / "tests" / "desktop" / "quickshell" / "qml").mkdir(parents=True)
            (repo / "cli" / "Cargo.toml").write_text(
                '[package]\nname = "fixture"\n', encoding="utf-8"
            )

            log_file = fixture / "qmllint.log"
            write_executable(mock_bin / "cargo", "#!/bin/sh\nexit 0\n")
            write_executable(
                qt_root / "bin" / "qmllint",
                "#!/bin/sh\n"
                "set -eu\n"
                'if [ "${1:-}" = --help ]; then\n'
                '  printf "%s\\n" "--ignore-settings --only-explicit-categories"\n'
                "  exit 0\n"
                "fi\n"
                "mode=test\n"
                'while [ "$#" -gt 0 ]; do\n'
                '  case "$1" in\n'
                "    -I) shift 2 ;;\n"
                "    --read-only-property=error) mode=production; shift ;;\n"
                "    -*) shift ;;\n"
                "    *) break ;;\n"
                "  esac\n"
                "done\n"
                "for file do\n"
                '  [ "$(cat "$file")" = valid-staged ]\n'
                '  printf "%s:%s\\n" "$mode" "$(basename "$file")" >> "$HOOK_QMLLINT_LOG"\n'
                "done\n",
            )

            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["QT_ROOT_DIR"] = str(qt_root)
            env["HOOK_QMLLINT_LOG"] = str(log_file)

            prod_file = repo / "symlinks" / "config" / "quickshell" / "bar" / "Bar.qml"
            test_file = repo / "tests" / "desktop" / "quickshell" / "qml" / "tst_Bar.qml"
            prod_file.write_text("valid-staged\n", encoding="utf-8")
            test_file.write_text("valid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(
                    [
                        "git",
                        "add",
                        "--",
                        "cli/Cargo.toml",
                        "symlinks/config/quickshell/bar/Bar.qml",
                        "tests/desktop/quickshell/qml/tst_Bar.qml",
                    ],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )
            prod_file.write_text("invalid-unstaged\n", encoding="utf-8")
            test_file.write_text("invalid-unstaged\n", encoding="utf-8")

            check_guards = str(REPO_ROOT / "hooks" / "check-ci-guards.sh")
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(),
                ["production:Bar.qml", "test:tst_Bar.qml"],
            )

            prod_file.write_text("invalid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(
                    ["git", "add", "--", "symlinks/config/quickshell/bar/Bar.qml"],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )
            prod_file.write_text("valid-staged\n", encoding="utf-8")
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("qmllint reported QML/JS lint issues", res.stdout + res.stderr)

    def test_staged_workflow_guard_forwards_shellcheck_flag(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo"
            (repo / ".github" / "workflows").mkdir(parents=True)

            log_file = fixture / "actionlint.log"
            write_executable(
                mock_bin / "actionlint",
                '#!/bin/sh\nset -eu\nprintf "%s\\n" "$@" > "$HOOK_ACTIONLINT_LOG"\n',
            )
            shellcheck_mock = mock_bin / "shellcheck"
            write_executable(shellcheck_mock, "#!/bin/sh\nexit 0\n")

            env = init_fixture_repository(repo)
            env["HOOK_ACTIONLINT_LOG"] = str(log_file)
            workflow = repo / ".github" / "workflows" / "sample.yml"
            workflow.write_text("name: Sample\non: push\njobs: {}\n", encoding="utf-8")
            self.assertEqual(
                run(
                    ["git", "add", "--", ".github/workflows/sample.yml"],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )

            check_guards = str(REPO_ROOT / "hooks" / "check-ci-guards.sh")
            env_with_sc = dict(env)
            env_with_sc["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            res = run(["sh", check_guards], cwd=repo, env=env_with_sc)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(),
                ["-shellcheck", str(shellcheck_mock), "-pyflakes=", ".github/workflows/sample.yml"],
            )

            # Without shellcheck on PATH, actionlint still runs with -shellcheck= disabled.
            no_sc_bin = fixture / "no-sc-bin"
            no_sc_bin.mkdir()
            write_executable(
                no_sc_bin / "actionlint",
                '#!/bin/sh\nset -eu\nprintf "%s\\n" "$@" > "$HOOK_ACTIONLINT_LOG"\n',
            )
            for tool in (
                "git",
                "python3",
                "xargs",
                "sh",
                "mktemp",
                "rm",
                "tr",
                "dirname",
                "mkdir",
                "cp",
                "cat",
                "sed",
                "grep",
                "env",
                "basename",
            ):
                resolved = shutil.which(tool)
                if resolved:
                    (no_sc_bin / tool).symlink_to(resolved)
            env_no_sc = dict(env)
            env_no_sc["PATH"] = str(no_sc_bin)
            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_guards], cwd=repo, env=env_no_sc)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertIn("Skipping actionlint shellcheck integration", res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(),
                ["-shellcheck=", "-pyflakes=", ".github/workflows/sample.yml"],
            )

    def test_staged_analyzer_and_contract_scripts_override_worktree(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo"
            (repo / "hooks").mkdir(parents=True)
            (repo / "cli" / "src" / "app" / "validation" / "scripts").mkdir(parents=True)
            (repo / ".github" / "workflows" / "scripts").mkdir(parents=True)
            shutil.copy2(
                REPO_ROOT / "hooks" / "check-ci-guards.sh", repo / "hooks" / "check-ci-guards.sh"
            )
            shutil.copy2(REPO_ROOT / "hooks" / "staged-tree.sh", repo / "hooks" / "staged-tree.sh")
            shutil.copy2(
                REPO_ROOT / ".github" / "workflows" / "scripts" / "ci_metadata.py",
                repo / ".github" / "workflows" / "scripts" / "ci_metadata.py",
            )
            shutil.copy2(
                REPO_ROOT / ".github" / "workflows" / "scripts" / "check_lint.py",
                repo / ".github" / "workflows" / "scripts" / "check_lint.py",
            )

            write_executable(mock_bin / "shellcheck", "#!/bin/sh\nexit 0\n")
            write_executable(mock_bin / "actionlint", "#!/bin/sh\nexit 0\n")
            write_executable(mock_bin / "ruff", "#!/bin/sh\nexit 0\n")
            write_executable(
                mock_bin / "pwsh",
                "#!/bin/sh\n"
                "set -eu\n"
                '[ "$1" = -NoProfile ] && [ "$2" = -File ]\n'
                'grep -q "STAGED-PS-ANALYZER" "$3"\n'
                'printf "ps-staged\\n" >> "$HOOK_INPUT_LOG"\n',
            )

            log_file = fixture / "checks.log"
            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)

            sc = repo / ".github" / "workflows" / "scripts" / "shellcheck.sh"
            ps = repo / ".github" / "workflows" / "scripts" / "psscriptanalyzer.ps1"
            contract = repo / ".github" / "workflows" / "scripts" / "check-ci-contract.py"
            release = repo / ".github" / "workflows" / "release.yml"

            sc.write_text(
                '#!/bin/sh\nprintf "sh-staged\\n" >> "$HOOK_INPUT_LOG"\n', encoding="utf-8"
            )
            ps.write_text("# STAGED-PS-ANALYZER\n", encoding="utf-8")
            contract.write_text(
                "import os, pathlib, sys\n"
                "pathlib.Path(os.environ['HOOK_INPUT_LOG']).open('a', encoding='utf-8').write('contract-staged\\n')\n"
                "sys.exit(0)\n",
                encoding="utf-8",
            )
            release.write_text("name: Release\n", encoding="utf-8")
            (repo / "sample.sh").write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            (repo / "sample.ps1").write_text("Write-Output 'ok'\n", encoding="utf-8")

            self.assertEqual(
                run(
                    [
                        "git",
                        "add",
                        "--",
                        ".github/workflows/scripts/shellcheck.sh",
                        ".github/workflows/scripts/psscriptanalyzer.ps1",
                        ".github/workflows/scripts/check-ci-contract.py",
                        ".github/workflows/release.yml",
                        "sample.sh",
                        "sample.ps1",
                    ],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )

            # Mutate the worktree copies to fail loudly if the hook reads them instead of the staged tree.
            sc.write_text("#!/bin/sh\nexit 99\n", encoding="utf-8")
            ps.write_text("# WORKTREE-MUTATED\n", encoding="utf-8")
            contract.write_text("import sys; sys.exit(99)\n", encoding="utf-8")

            res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(),
                ["sh-staged", "ps-staged", "contract-staged"],
            )
