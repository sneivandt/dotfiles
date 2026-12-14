"""Shell and PowerShell guards must preserve unusual staged filenames."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

from .helpers import REPO_ROOT, init_fixture_repository, run, write_executable


class StagedQuotingTests(unittest.TestCase):
    def test_staged_quoted_shell(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            repo = fixture / "repo"
            mock_bin = fixture / "mock-bin"
            (repo / "hooks").mkdir(parents=True)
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
            # Isolate the hook's selection and forwarding from the analyzer itself.
            (repo / ".github" / "workflows" / "scripts" / "shellcheck.sh").write_text(
                "#!/bin/sh\n"
                "set -eu\n"
                '[ "$#" -eq 1 ]\n'
                '[ "${1##*/}" = "$HOOK_EXPECTED_SHELL_FILE" ]\n'
                'printf "shellcheck\\n" >> "$HOOK_INPUT_LOG"\n'
                '[ "$(cat "$1")" = valid-staged ]\n',
                encoding="utf-8",
            )
            write_executable(mock_bin / "shellcheck", "#!/bin/sh\nexit 0\n")

            log_file = fixture / "checks.log"
            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)

            filenames = (
                "script with spaces.sh",
                "caf\u00e9.sh",
                "tab\tname.sh",
                "line\nbreak.sh",
                'quote"name.sh',
                "-option.sh",
                "glob[name].sh",
            )
            for filename in filenames:
                if sys.platform == "win32" and any(ch in filename for ch in ('"', "\t", "\n")):
                    continue
                with self.subTest(filename=filename):
                    env["HOOK_EXPECTED_SHELL_FILE"] = filename
                    target = repo / filename
                    target.write_text("valid-staged\n", encoding="utf-8")
                    self.assertEqual(
                        run(["git", "add", "--", filename], cwd=repo, env=env).returncode, 0
                    )
                    target.write_text("invalid-unstaged\n", encoding="utf-8")
                    log_file.write_text("", encoding="utf-8")
                    res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8").strip(), "shellcheck")

                    target.write_text("invalid-staged\n", encoding="utf-8")
                    self.assertEqual(
                        run(["git", "add", "--", filename], cwd=repo, env=env).returncode, 0
                    )
                    target.write_text("valid-staged\n", encoding="utf-8")
                    res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
                    self.assertNotEqual(res.returncode, 0)
                    self.assertIn("ShellCheck reported issues", res.stdout + res.stderr)

                    self.assertEqual(
                        run(["git", "add", "--", filename], cwd=repo, env=env).returncode, 0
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
                                "fixture",
                            ],
                            cwd=repo,
                            env=env,
                        ).returncode,
                        0,
                    )
                    renamed = f"renamed {filename}"
                    self.assertEqual(
                        run(["git", "mv", "--", filename, renamed], cwd=repo, env=env).returncode, 0
                    )
                    env["HOOK_EXPECTED_SHELL_FILE"] = renamed
                    log_file.write_text("", encoding="utf-8")
                    res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8").strip(), "shellcheck")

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
                                "rename",
                            ],
                            cwd=repo,
                            env=env,
                        ).returncode,
                        0,
                    )
                    self.assertEqual(
                        run(["git", "rm", "-q", "--", renamed], cwd=repo, env=env).returncode, 0
                    )
                    log_file.write_text("", encoding="utf-8")
                    res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8"), "")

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
                                "deletion",
                            ],
                            cwd=repo,
                            env=env,
                        ).returncode,
                        0,
                    )
                    res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8"), "")

    def test_staged_quoted_powershell(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            repo = fixture / "repo"
            mock_bin = fixture / "mock-bin"
            write_executable(
                mock_bin / "pwsh",
                "#!/bin/sh\n"
                "set -eu\n"
                '[ "$1" = -NoProfile ] && [ "$2" = -File ]\n'
                "shift 3\n"
                '[ "$#" -eq 1 ]\n'
                '[ "$1" = "./$HOOK_EXPECTED_FILE" ]\n'
                'printf "powershell\\n" >> "$HOOK_INPUT_LOG"\n'
                '[ "$(cat "$1")" = valid-staged ]\n',
            )
            log_file = fixture / "checks.log"
            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)

            filenames = (
                "script with spaces.ps1",
                "tab\tname.psm1",
                "line\nbreak.psd1",
                'quote"name.ps1',
                "-option.ps1",
                "glob[name].ps1",
            )
            check_guards = str(REPO_ROOT / "hooks" / "check-ci-guards.sh")
            check_rust = str(REPO_ROOT / "hooks" / "check-rust.sh")
            for filename in filenames:
                if sys.platform == "win32" and any(ch in filename for ch in ('"', "\t", "\n")):
                    continue
                with self.subTest(filename=filename):
                    env["HOOK_EXPECTED_FILE"] = filename
                    target = repo / filename
                    target.write_text("valid-staged\n", encoding="utf-8")
                    self.assertEqual(
                        run(["git", "add", "--", filename], cwd=repo, env=env).returncode, 0
                    )
                    target.write_text("invalid-unstaged\n", encoding="utf-8")
                    log_file.write_text("", encoding="utf-8")
                    res = run(["sh", check_rust], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8"), "")
                    res = run(["sh", check_guards], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8").strip(), "powershell")

                    target.write_text("invalid-staged\n", encoding="utf-8")
                    self.assertEqual(
                        run(["git", "add", "--", filename], cwd=repo, env=env).returncode, 0
                    )
                    target.write_text("valid-staged\n", encoding="utf-8")
                    res = run(["sh", check_guards], cwd=repo, env=env)
                    self.assertNotEqual(res.returncode, 0)
                    self.assertIn("PSScriptAnalyzer reported issues", res.stdout + res.stderr)

                    self.assertEqual(
                        run(["git", "add", "--", filename], cwd=repo, env=env).returncode, 0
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
                                "fixture",
                            ],
                            cwd=repo,
                            env=env,
                        ).returncode,
                        0,
                    )
                    renamed = f"renamed {filename}"
                    self.assertEqual(
                        run(["git", "mv", "--", filename, renamed], cwd=repo, env=env).returncode, 0
                    )
                    env["HOOK_EXPECTED_FILE"] = renamed
                    log_file.write_text("", encoding="utf-8")
                    res = run(["sh", check_guards], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8").strip(), "powershell")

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
                                "rename",
                            ],
                            cwd=repo,
                            env=env,
                        ).returncode,
                        0,
                    )
                    self.assertEqual(
                        run(["git", "rm", "-q", "--", renamed], cwd=repo, env=env).returncode, 0
                    )
                    log_file.write_text("", encoding="utf-8")
                    res = run(["sh", check_guards], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8"), "")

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
                                "deletion",
                            ],
                            cwd=repo,
                            env=env,
                        ).returncode,
                        0,
                    )
                    res = run(["sh", check_guards], cwd=repo, env=env)
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    self.assertEqual(log_file.read_text(encoding="utf-8"), "")

            # Ensure argv construction preserves multiple staged inputs in one batch.
            write_executable(
                mock_bin / "pwsh",
                "#!/bin/sh\n"
                "set -eu\n"
                "shift 3\n"
                '[ "$#" -eq 2 ]\n'
                '[ "$1" = ./first.ps1 ] && [ "$2" = \'./second file.psd1\' ]\n'
                "for file do\n"
                '  [ "$(cat "$file")" = valid-staged ]\n'
                "done\n"
                'printf "powershell-batch\\n" >> "$HOOK_INPUT_LOG"\n',
            )
            (repo / "first.ps1").write_text("valid-staged\n", encoding="utf-8")
            (repo / "second file.psd1").write_text("valid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(
                    ["git", "add", "--", "first.ps1", "second file.psd1"], cwd=repo, env=env
                ).returncode,
                0,
            )
            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(log_file.read_text(encoding="utf-8").strip(), "powershell-batch")

            (repo / "second file.psd1").write_text("invalid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(["git", "add", "--", "second file.psd1"], cwd=repo, env=env).returncode, 0
            )
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("PSScriptAnalyzer reported issues", res.stdout + res.stderr)
