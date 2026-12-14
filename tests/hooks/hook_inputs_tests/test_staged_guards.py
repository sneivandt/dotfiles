"""Staged-input regression tests for hooks/check-ci-guards.sh and hooks/check-rust.sh."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

from .helpers import REPO_ROOT, init_fixture_repository, run, write_executable


class StagedGuardTests(unittest.TestCase):
    def test_fixture_git_context(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            caller = fixture / "caller"
            child = fixture / "child"

            caller_env = init_fixture_repository(caller)
            (caller / "marker").write_text("caller\n", encoding="utf-8")
            self.assertEqual(
                run(["git", "add", "marker"], cwd=caller, env=caller_env).returncode, 0
            )
            caller_tree = run(["git", "write-tree"], cwd=caller, env=caller_env).stdout.strip()

            child_env = init_fixture_repository(child, base_env=caller_env)
            (child / "marker").write_text("child\n", encoding="utf-8")
            self.assertEqual(run(["git", "add", "marker"], cwd=child, env=child_env).returncode, 0)
            self.assertEqual(
                run(["git", "show", ":marker"], cwd=child, env=child_env).stdout.strip(), "child"
            )

            self.assertEqual(
                run(["git", "write-tree"], cwd=caller, env=caller_env).stdout.strip(), caller_tree
            )

    def test_staged_ci_guards(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo [literal]"
            for sub in ("hooks", "cli", "conf"):
                (repo / sub).mkdir(parents=True)

            write_executable(
                mock_bin / "shellcheck",
                "#!/bin/sh\n"
                "set -eu\n"
                "for file do\n"
                '  case "$file" in --*) continue ;; esac\n'
                '  [ "$(cat "$file")" = valid-staged ]\n'
                "done\n"
                'printf "shellcheck\\n" >> "$HOOK_INPUT_LOG"\n',
            )
            write_executable(
                mock_bin / "cargo",
                "#!/bin/sh\n"
                "set -eu\n"
                '[ "$1" = run ]\n'
                '[ -n "${DOTFILES_VERSION:-}" ]\n'
                'case "${CARGO_TARGET_DIR:-}" in\n'
                "  */cli/target/hooks) ;;\n"
                "  *) exit 1 ;;\n"
                "esac\n"
                'while [ "$#" -gt 0 ]; do\n'
                '  if [ "$1" = --root ]; then\n'
                "    shift\n"
                '    case "$1" in */.git/*) exit 1 ;; esac\n'
                '    [ "$(cat "$1/conf/fixture.toml")" = \'state = "staged-config"\' ]\n'
                '    [ ! -e "$1/conf/untracked.toml" ]\n'
                '    printf "config\\n" >> "$HOOK_INPUT_LOG"\n'
                "    exit 0\n"
                "  fi\n"
                "  shift\n"
                "done\n"
                "exit 1\n",
            )

            log_file = fixture / "checks.log"
            env = init_fixture_repository(repo)
            env.pop("CARGO_TARGET_DIR", None)
            env.pop("DOTFILES_VERSION", None)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)

            (repo / "hooks" / "script with spaces.sh").write_text(
                "valid-staged\n", encoding="utf-8"
            )
            (repo / "cli" / "Cargo.toml").write_text(
                '[dependencies]\nexample = "1"\n', encoding="utf-8"
            )
            (repo / "conf" / "fixture.toml").write_text(
                'state = "staged-config"\n', encoding="utf-8"
            )
            self.assertEqual(
                run(["git", "add", "hooks", "cli", "conf"], cwd=repo, env=env).returncode, 0
            )

            (repo / "hooks" / "script with spaces.sh").write_text(
                "invalid-unstaged\n", encoding="utf-8"
            )
            (repo / "conf" / "fixture.toml").write_text(
                'state = "unstaged-config"\n', encoding="utf-8"
            )
            (repo / "conf" / "untracked.toml").write_text(
                'state = "untracked-config"\n', encoding="utf-8"
            )
            res = run(["sh", str(REPO_ROOT / "hooks" / "check-ci-guards.sh")], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(), ["config", "shellcheck"]
            )

            (repo / "hooks" / "script with spaces.sh").write_text(
                "invalid-staged\n", encoding="utf-8"
            )
            self.assertEqual(run(["git", "add", "hooks"], cwd=repo, env=env).returncode, 0)
            (repo / "hooks" / "script with spaces.sh").write_text(
                "valid-staged\n", encoding="utf-8"
            )
            res = run(["sh", str(REPO_ROOT / "hooks" / "check-ci-guards.sh")], cwd=repo, env=env)
            self.assertNotEqual(
                res.returncode, 0, "CI guards accepted invalid staged shell content"
            )
            self.assertIn("ShellCheck reported issues", res.stdout + res.stderr)

            self.assertEqual(run(["git", "add", "hooks"], cwd=repo, env=env).returncode, 0)
            (repo / "hooks" / "script with spaces.sh").unlink()
            (repo / "conf" / "fixture.toml").write_text(
                'state = "staged-config"\n', encoding="utf-8"
            )
            log_file.write_text("", encoding="utf-8")
            res = run(["sh", str(REPO_ROOT / "hooks" / "check-ci-guards.sh")], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(), ["config", "shellcheck"]
            )

            (repo / "conf" / "fixture.toml").write_text(
                'state = "invalid-staged"\n', encoding="utf-8"
            )
            self.assertEqual(
                run(["git", "add", "conf/fixture.toml"], cwd=repo, env=env).returncode, 0
            )
            (repo / "conf" / "fixture.toml").write_text(
                'state = "staged-config"\n', encoding="utf-8"
            )
            res = run(["sh", str(REPO_ROOT / "hooks" / "check-ci-guards.sh")], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0, "CI guards accepted invalid staged config")
            self.assertIn("configuration validation failed", res.stdout + res.stderr)
            self.assertEqual(
                run(["git", "add", "conf/fixture.toml"], cwd=repo, env=env).returncode, 0
            )

            (repo / "cli" / "Cargo.toml").write_text(
                '[dependencies]\nexample = "*"\n', encoding="utf-8"
            )
            self.assertEqual(run(["git", "add", "cli"], cwd=repo, env=env).returncode, 0)
            (repo / "cli" / "Cargo.toml").write_text(
                '[dependencies]\nexample = "1"\n', encoding="utf-8"
            )
            res = run(["sh", str(REPO_ROOT / "hooks" / "check-ci-guards.sh")], cwd=repo, env=env)
            self.assertNotEqual(
                res.returncode, 0, "CI guards accepted a staged wildcard dependency"
            )
            self.assertIn("wildcard dependency", res.stdout + res.stderr)

    def test_staged_ci_guard_deletions(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo"
            for sub in ("cli", "conf", "symlinks", "docs", "hooks"):
                (repo / sub).mkdir(parents=True)

            write_executable(
                mock_bin / "cargo",
                "#!/bin/sh\n"
                "set -eu\n"
                '[ "$1" = run ]\n'
                'printf "config\\n" >> "$HOOK_INPUT_LOG"\n'
                'while [ "$#" -gt 0 ]; do\n'
                '  if [ "$1" = --root ]; then\n'
                "    shift\n"
                '    [ -f "$1/conf/required.toml" ] && [ -f "$1/symlinks/required" ]\n'
                "    exit $?\n"
                "  fi\n"
                "  shift\n"
                "done\n"
                "exit 1\n",
            )
            write_executable(
                mock_bin / "shellcheck",
                "#!/bin/sh\n"
                'echo "Deleted-only scripts must not be sent to ShellCheck" >&2\n'
                "exit 1\n",
            )

            log_file = fixture / "checks.log"
            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)
            env["DOTFILES_HOOKS_FULL"] = "1"

            (repo / "cli" / "Cargo.toml").write_text(
                '[package]\nname = "fixture"\nversion = "0.1.0"\n', encoding="utf-8"
            )
            (repo / "conf" / "required.toml").write_text("required\n", encoding="utf-8")
            (repo / "symlinks" / "required").write_text("required\n", encoding="utf-8")
            (repo / "hooks" / "removed.sh").write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            self.assertEqual(
                run(
                    ["git", "add", "cli", "conf", "symlinks", "hooks"], cwd=repo, env=env
                ).returncode,
                0,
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

            check_guards = str(REPO_ROOT / "hooks" / "check-ci-guards.sh")
            for change in ("delete-config", "rename-config", "rename-source"):
                with self.subTest(change=change):
                    self.assertEqual(
                        run(["git", "reset", "--hard", "-q", "HEAD"], cwd=repo, env=env).returncode,
                        0,
                    )
                    (repo / "docs").mkdir(exist_ok=True)
                    if change == "delete-config":
                        self.assertEqual(
                            run(
                                ["git", "rm", "-q", "conf/required.toml"], cwd=repo, env=env
                            ).returncode,
                            0,
                        )
                        (repo / "conf").mkdir(exist_ok=True)
                        (repo / "conf" / "required.toml").write_text("required\n", encoding="utf-8")
                    elif change == "rename-config":
                        self.assertEqual(
                            run(
                                ["git", "mv", "conf/required.toml", "docs/required.md"],
                                cwd=repo,
                                env=env,
                            ).returncode,
                            0,
                        )
                    else:
                        self.assertEqual(
                            run(
                                ["git", "mv", "symlinks/required", "docs/required.txt"],
                                cwd=repo,
                                env=env,
                            ).returncode,
                            0,
                        )
                    log_file.write_text("", encoding="utf-8")
                    res = run(["sh", check_guards], cwd=repo, env=env)
                    self.assertNotEqual(res.returncode, 0, f"Full guards accepted {change}")
                    self.assertEqual(log_file.read_text(encoding="utf-8").strip(), "config")
                    self.assertIn("configuration validation failed", res.stdout + res.stderr)

            self.assertEqual(
                run(["git", "reset", "--hard", "-q", "HEAD"], cwd=repo, env=env).returncode, 0
            )
            self.assertEqual(
                run(["git", "rm", "-q", "hooks/removed.sh"], cwd=repo, env=env).returncode, 0
            )
            res = run(["sh", check_guards], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)

    def test_standalone_hooks_detect_staged_files_from_subdirectory(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo"
            for sub in ("cli", "conf", "hooks", ".github/workflows/scripts", ".github/linters"):
                (repo / sub).mkdir(parents=True)

            write_executable(
                mock_bin / "cargo",
                "#!/bin/sh\n"
                "set -eu\n"
                'printf "cargo:%s\\n" "$1" >> "$HOOK_INPUT_LOG"\n'
                'if [ "$1" = fmt ]; then\n'
                "  exit 1\n"
                "fi\n"
                "exit 0\n",
            )
            write_executable(
                mock_bin / "rustc",
                '#!/bin/sh\nprintf "rustc 1.91.0 (fixture)\\n"\n',
            )
            write_executable(
                mock_bin / "shellcheck",
                '#!/bin/sh\nset -eu\nprintf "shellcheck\\n" >> "$HOOK_INPUT_LOG"\nexit 0\n',
            )
            log_file = fixture / "checks.log"
            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)

            (repo / "cli" / "Cargo.toml").write_text(
                '[package]\nname = "fixture"\nrust-version = "1.91"\n', encoding="utf-8"
            )
            (repo / "cli" / "rust-toolchain.toml").write_text(
                '[toolchain]\nchannel = "1.91.0"\n', encoding="utf-8"
            )
            (repo / "hooks" / "helper.sh").write_text("#!/bin/sh\necho ok\n", encoding="utf-8")
            for relative in (
                ".github/workflows/scripts/ci_metadata.py",
                ".github/linters/ruff.toml",
            ):
                shutil.copy2(REPO_ROOT / relative, repo / relative)
            self.assertEqual(
                run(
                    [
                        "git",
                        "add",
                        "cli/Cargo.toml",
                        "cli/rust-toolchain.toml",
                        "hooks/helper.sh",
                        ".github/workflows/scripts/ci_metadata.py",
                    ],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )

            subdir = repo / "cli"
            res_rust = run(["sh", str(REPO_ROOT / "hooks" / "check-rust.sh")], cwd=subdir, env=env)
            self.assertNotEqual(
                res_rust.returncode,
                0,
                "check-rust.sh missed staged cli/Cargo.toml when invoked from cli/",
            )
            self.assertIn("cargo:fmt", log_file.read_text(encoding="utf-8").splitlines())

            log_file.write_text("", encoding="utf-8")
            res_guards = run(
                ["sh", str(REPO_ROOT / "hooks" / "check-ci-guards.sh")], cwd=subdir, env=env
            )
            self.assertEqual(res_guards.returncode, 0, res_guards.stdout + res_guards.stderr)
            self.assertIn("shellcheck", log_file.read_text(encoding="utf-8").splitlines())

    def test_pre_commit_shares_single_staged_export_and_fast_guards(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            repo = fixture / "repo"
            for sub in (
                "hooks",
                "cli/src",
                "symlinks/local/bin",
                ".github/workflows/scripts",
                ".github/linters",
                ".agents/skills/skill-maintenance/scripts",
                ".agents/skills/sample-skill",
            ):
                (repo / sub).mkdir(parents=True)

            real_git = shutil.which("git")
            self.assertIsNotNone(real_git)
            checkout_log = fixture / "checkout-index.log"
            guard_log = fixture / "guards.log"

            # Wrap git to count checkout-index calls while forwarding all git commands.
            write_executable(
                mock_bin / "git",
                "#!/bin/sh\n"
                "for arg do\n"
                '  if [ "$arg" = "checkout-index" ]; then\n'
                '    printf "checkout-index\\n" >> "$CHECKOUT_LOG"\n'
                "    break\n"
                "  fi\n"
                "done\n"
                f'exec "{real_git}" "$@"\n',
            )
            write_executable(
                mock_bin / "rustc",
                "#!/bin/sh\n"
                'if [ "${1:-}" = "--version" ]; then printf "rustc 1.95.0 (fixture)\\n"; exit 0; fi\n'
                "exit 0\n",
            )
            write_executable(
                mock_bin / "cargo",
                '#!/bin/sh\nprintf "cargo:%s\\n" "$1" >> "$GUARD_LOG"\nexit 0\n',
            )
            write_executable(
                mock_bin / "ruff",
                '#!/bin/sh\nprintf "ruff:%s\\n" "$*" >> "$GUARD_LOG"\nexit 0\n',
            )
            write_executable(
                mock_bin / "actionlint",
                "#!/bin/sh\n"
                'printf "actionlint:%s\\n" "$*" >> "$GUARD_LOG"\n'
                'while [ "$#" -gt 0 ]; do\n'
                '  case "$1" in\n'
                "    -shellcheck) shift 2 ;;\n"
                "    -shellcheck=*|-pyflakes=*) shift ;;\n"
                "    *) break ;;\n"
                "  esac\n"
                "done\n"
                "for file do\n"
                '  grep -q "valid-workflow" "$file" || exit 1\n'
                "done\n",
            )

            for hook_file in (
                "pre-commit",
                "staged-tree.sh",
                "check-sensitive.sh",
                "check-rust.sh",
                "check-ci-guards.sh",
                "check-toolchain.sh",
                "sensitive-patterns.ini",
                "sensitive-allowlist.ini",
            ):
                shutil.copy2(REPO_ROOT / "hooks" / hook_file, repo / "hooks" / hook_file)
            shutil.copy2(
                REPO_ROOT / ".github" / "linters" / "ruff.toml",
                repo / ".github" / "linters" / "ruff.toml",
            )
            for script_name in (
                "check-doc-links.py",
                "check-structured-files.py",
                "check_lint.py",
                "ci_metadata.py",
                "workflow_yaml.py",
            ):
                shutil.copy2(
                    REPO_ROOT / ".github" / "workflows" / "scripts" / script_name,
                    repo / ".github" / "workflows" / "scripts" / script_name,
                )
            shutil.copy2(
                REPO_ROOT
                / ".agents"
                / "skills"
                / "skill-maintenance"
                / "scripts"
                / "check-skills.py",
                repo / ".agents" / "skills" / "skill-maintenance" / "scripts" / "check-skills.py",
            )

            env = init_fixture_repository(repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["CHECKOUT_LOG"] = str(checkout_log)
            env["GUARD_LOG"] = str(guard_log)

            (repo / "cli" / "Cargo.toml").write_text(
                '[package]\nname = "fixture"\nversion = "0.1.0"\n', encoding="utf-8"
            )
            (repo / "cli" / "rust-toolchain.toml").write_text(
                '[toolchain]\nchannel = "1.95.0"\n', encoding="utf-8"
            )
            (repo / "cli" / "src" / "lib.rs").write_text("pub fn ok() {}\n", encoding="utf-8")
            (repo / "symlinks" / "local" / "bin" / "code-insiders").write_text(
                "#!/usr/bin/env python3\nprint('ok')\n", encoding="utf-8"
            )
            (repo / ".github" / "workflows" / "sample.yml").write_text(
                "name: valid-workflow\n", encoding="utf-8"
            )
            (repo / "README.md").write_text("# Doc\n[self](README.md)\n", encoding="utf-8")
            (repo / ".agents" / "skills" / "sample-skill" / "SKILL.md").write_text(
                "---\nname: sample-skill\ndescription: >-\n  Fixture skill.\n---\n",
                encoding="utf-8",
            )
            self.assertEqual(
                run(
                    [
                        "git",
                        "add",
                        "cli",
                        "symlinks",
                        ".github",
                        "README.md",
                        ".agents",
                    ],
                    cwd=repo,
                    env=env,
                ).returncode,
                0,
            )

            checkout_log.write_text("", encoding="utf-8")
            guard_log.write_text("", encoding="utf-8")
            res = run(["sh", "hooks/pre-commit"], cwd=repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                len(checkout_log.read_text(encoding="utf-8").splitlines()),
                1,
                "pre-commit should export the staged tree once across check-rust.sh and check-ci-guards.sh",
            )
            logged = guard_log.read_text(encoding="utf-8")
            self.assertIn("symlinks/local/bin/code-insiders", logged)
            self.assertIn("actionlint:", logged)
            self.assertIn(".github/workflows/sample.yml", logged)

            # Staged broken doc link fails even when working tree is fixed.
            (repo / "README.md").write_text("# Doc\n[broken](missing.md)\n", encoding="utf-8")
            self.assertEqual(run(["git", "add", "README.md"], cwd=repo, env=env).returncode, 0)
            (repo / "README.md").write_text("# Doc\n[self](README.md)\n", encoding="utf-8")
            res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("documentation link check failed", res.stdout + res.stderr)
            self.assertEqual(run(["git", "add", "README.md"], cwd=repo, env=env).returncode, 0)

            # Staged broken skill frontmatter fails even when working tree is fixed.
            skill = repo / ".agents" / "skills" / "sample-skill" / "SKILL.md"
            skill.write_text(
                "---\nname: wrong-name\ndescription: >-\n  Bad.\n---\n", encoding="utf-8"
            )
            self.assertEqual(
                run(
                    ["git", "add", ".agents/skills/sample-skill/SKILL.md"], cwd=repo, env=env
                ).returncode,
                0,
            )
            skill.write_text(
                "---\nname: sample-skill\ndescription: >-\n  Fixture skill.\n---\n",
                encoding="utf-8",
            )
            res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("agent skill metadata check failed", res.stdout + res.stderr)
            self.assertEqual(
                run(
                    ["git", "add", ".agents/skills/sample-skill/SKILL.md"], cwd=repo, env=env
                ).returncode,
                0,
            )

            # Staged broken JSON fails even when working tree is fixed.
            structured = repo / "sample.json"
            structured.write_text('{"dup": 1, "dup": 2}\n', encoding="utf-8")
            self.assertEqual(run(["git", "add", "sample.json"], cwd=repo, env=env).returncode, 0)
            structured.write_text('{"dup": 1}\n', encoding="utf-8")
            res = run(["sh", "hooks/check-ci-guards.sh"], cwd=repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("Structured file validation reported issues", res.stdout + res.stderr)

            # check_lint.py powershell must fail loudly when pwsh is absent.
            no_pwsh_bin = fixture / "no-pwsh-bin"
            no_pwsh_bin.mkdir()
            lint_runner = str(REPO_ROOT / ".github" / "workflows" / "scripts" / "check_lint.py")
            no_pwsh_env = dict(env, PATH=str(no_pwsh_bin), DIR=str(REPO_ROOT))
            res = run(
                [sys.executable, "-B", lint_runner, "powershell"], cwd=REPO_ROOT, env=no_pwsh_env
            )
            self.assertNotEqual(
                res.returncode, 0, "check_lint.py powershell should fail when pwsh is unavailable"
            )
            self.assertIn("pwsh is not installed", res.stdout + res.stderr)
