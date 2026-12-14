"""Rust and ShellCheck inputs from the staged snapshot, not the working tree."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

from .helpers import REPO_ROOT, init_fixture_repository, run, write_executable


class StagedSnapshotTests(unittest.TestCase):
    def test_rust_and_shellcheck_inputs(self) -> None:
        with tempfile.TemporaryDirectory() as fixture_str:
            fixture = Path(fixture_str)
            mock_bin = fixture / "mock-bin"
            index_repo = fixture / "index repo"
            (index_repo / "cli" / "src").mkdir(parents=True)
            (index_repo / "conf").mkdir(parents=True)

            write_executable(
                mock_bin / "cargo",
                "#!/bin/sh\n"
                "set -eu\n"
                'printf "%s\\n" "$1" >> "$HOOK_INPUT_LOG"\n'
                'if [ -n "${EXPECT_HOOK_CARGO_ENV:-}" ]; then\n'
                '  [ -n "${DOTFILES_VERSION:-}" ]\n'
                '  case "${CARGO_TARGET_DIR:-}" in */cli/target/hooks) ;; *) exit 1 ;; esac\n'
                "fi\n"
                '[ "$(cat src/lib.rs)" = valid-staged ]\n'
                '[ "$(cat ../conf/fixture.toml)" = \'state = "staged-config"\' ]\n'
                "[ ! -e src/untracked.rs ]\n"
                'exit "${MOCK_CARGO_EXIT:-0}"\n',
            )
            write_executable(
                mock_bin / "rustc",
                "#!/bin/sh\n"
                'if [ "$1" = --version ]; then\n'
                '  printf "rustc %s (fixture)\\n" "${MOCK_RUST_VERSION:-1.95.0}"\n'
                "else\n"
                "  exit 1\n"
                "fi\n",
            )
            write_executable(
                mock_bin / "pwsh",
                "#!/bin/sh\n"
                "set -eu\n"
                '[ "$1" = -NoProfile ] && [ "$2" = -File ]\n'
                "shift 3\n"
                '[ "$#" -eq 1 ]\n'
                '[ "$(cat "$1")" = valid-staged ]\n'
                'printf "powershell\\n" >> "$HOOK_INPUT_LOG"\n',
            )
            write_executable(
                mock_bin / "shellcheck",
                "#!/bin/sh\n"
                "set -eu\n"
                "for file do\n"
                '  case "$file" in --*) continue ;; esac\n'
                '  [ -f "$file" ] || { printf "Missing ShellCheck input: %s\\n" "$file" >&2; exit 2; }\n'
                '  basename "$file" >> "$HOOK_INPUT_LOG"\n'
                "done\n"
                'exit "${SHELLCHECK_EXIT:-0}"\n',
            )

            log_file = fixture / "checks.log"
            env = init_fixture_repository(index_repo)
            env["PATH"] = f"{mock_bin}{os.pathsep}{env.get('PATH', '')}"
            env["HOOK_INPUT_LOG"] = str(log_file)

            check_rust = str(REPO_ROOT / "hooks" / "check-rust.sh")
            (index_repo / "cli" / "Cargo.toml").write_text(
                '[package]\nname = "fixture"\nversion = "0.1.0"\n', encoding="utf-8"
            )
            (index_repo / "cli" / "rust-toolchain.toml").write_text(
                '[toolchain]\nchannel = "1.95.0"\n', encoding="utf-8"
            )
            (index_repo / "cli" / "src" / "lib.rs").write_text("invalid-staged\n", encoding="utf-8")
            (index_repo / "script with spaces.ps1").write_text("valid-staged\n", encoding="utf-8")
            (index_repo / "conf" / "fixture.toml").write_text(
                'state = "staged-config"\n', encoding="utf-8"
            )
            self.assertEqual(
                run(
                    ["git", "add", "cli", "conf", "script with spaces.ps1"], cwd=index_repo, env=env
                ).returncode,
                0,
            )
            (index_repo / "cli" / "src" / "lib.rs").write_text("valid-staged\n", encoding="utf-8")
            res = run(["sh", check_rust], cwd=index_repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("Commit aborted", res.stdout + res.stderr)

            self.assertEqual(
                run(["git", "add", "cli/src/lib.rs"], cwd=index_repo, env=env).returncode, 0
            )
            (index_repo / "cli" / "src" / "lib.rs").write_text(
                "invalid-unstaged\n", encoding="utf-8"
            )
            (index_repo / "conf" / "fixture.toml").write_text(
                'state = "unstaged-config"\n', encoding="utf-8"
            )
            (index_repo / "cli" / "src" / "untracked.rs").write_text(
                "untracked\n", encoding="utf-8"
            )
            (index_repo / "script with spaces.ps1").unlink()
            log_file.write_text("", encoding="utf-8")
            full_env = dict(env, EXPECT_HOOK_CARGO_ENV="1", DOTFILES_HOOKS_FULL="1")
            full_env.pop("CARGO_TARGET_DIR", None)
            full_env.pop("DOTFILES_VERSION", None)
            check_guards = str(REPO_ROOT / "hooks" / "check-ci-guards.sh")
            res = run(["sh", check_rust], cwd=index_repo, env=full_env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(), ["fmt", "clippy", "test"]
            )

            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_guards], cwd=index_repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                log_file.read_text(encoding="utf-8").splitlines(), ["run", "powershell"]
            )

            (index_repo / "script with spaces.ps1").write_text("invalid-staged\n", encoding="utf-8")
            self.assertEqual(
                run(["git", "add", "script with spaces.ps1"], cwd=index_repo, env=env).returncode, 0
            )
            (index_repo / "script with spaces.ps1").write_text("valid-staged\n", encoding="utf-8")
            res = run(["sh", check_guards], cwd=index_repo, env=env)
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("PSScriptAnalyzer reported issues", res.stdout + res.stderr)

            # Compiler pin and Cargo-only staged changes
            (index_repo / "cli" / "src" / "untracked.rs").unlink(missing_ok=True)
            (index_repo / "cli" / "src" / "lib.rs").write_text("valid-staged\n", encoding="utf-8")
            (index_repo / "script with spaces.ps1").write_text("valid-staged\n", encoding="utf-8")
            (index_repo / "conf" / "fixture.toml").write_text(
                'state = "staged-config"\n', encoding="utf-8"
            )
            self.assertEqual(
                run(
                    ["git", "add", "cli", "conf", "script with spaces.ps1"], cwd=index_repo, env=env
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
                        "commit",
                        "-qm",
                        "baseline",
                    ],
                    cwd=index_repo,
                    env=env,
                ).returncode,
                0,
            )

            for rel_path in (
                "cli/Cargo.toml",
                "cli/Cargo.lock",
                "cli/rust-toolchain.toml",
                "cli/.cargo/config.toml",
                ".cargo/config.toml",
            ):
                target = index_repo / rel_path
                target.parent.mkdir(parents=True, exist_ok=True)
                with target.open("a", encoding="utf-8") as handle:
                    handle.write("\n# staged change\n")
                self.assertEqual(
                    run(["git", "add", rel_path], cwd=index_repo, env=env).returncode, 0
                )
                log_file.write_text("", encoding="utf-8")
                res = run(["sh", check_rust], cwd=index_repo, env=env)
                self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                self.assertEqual(
                    log_file.read_text(encoding="utf-8").splitlines(),
                    ["fmt", "clippy"],
                    f"Failed on {rel_path}",
                )
                self.assertEqual(
                    run(
                        [
                            "git",
                            "-c",
                            "user.name=Fixture",
                            "-c",
                            "user.email=fixture@test.local",
                            "commit",
                            "-qm",
                            "fixture",
                        ],
                        cwd=index_repo,
                        env=env,
                    ).returncode,
                    0,
                )

            self.assertEqual(
                run(
                    ["git", "rm", "-q", "cli/.cargo/config.toml"], cwd=index_repo, env=env
                ).returncode,
                0,
            )
            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_rust], cwd=index_repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(log_file.read_text(encoding="utf-8").splitlines(), ["fmt", "clippy"])

            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_rust], cwd=index_repo, env=dict(env, MOCK_RUST_VERSION="1.99.0"))
            self.assertNotEqual(res.returncode, 0)
            self.assertIn("Pinned Rust 1.95.0 required", res.stdout + res.stderr)
            self.assertEqual(log_file.read_text(encoding="utf-8"), "")

            # A working-tree pin must not override the staged pin.
            (index_repo / "cli" / "rust-toolchain.toml").write_text(
                '[toolchain]\nchannel = "1.99.0"\n', encoding="utf-8"
            )
            res = run(["sh", check_rust], cwd=index_repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                run(
                    ["git", "restore", "cli/rust-toolchain.toml"], cwd=index_repo, env=env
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
                        "commit",
                        "-qm",
                        "deletion",
                    ],
                    cwd=index_repo,
                    env=env,
                ).returncode,
                0,
            )

            self.assertEqual(
                run(
                    ["git", "mv", ".cargo/config.toml", ".cargo/config"], cwd=index_repo, env=env
                ).returncode,
                0,
            )
            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_rust], cwd=index_repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(log_file.read_text(encoding="utf-8").splitlines(), ["fmt", "clippy"])
            self.assertEqual(
                run(
                    [
                        "git",
                        "-c",
                        "user.name=Fixture",
                        "-c",
                        "user.email=fixture@test.local",
                        "commit",
                        "-qm",
                        "rename",
                    ],
                    cwd=index_repo,
                    env=env,
                ).returncode,
                0,
            )

            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_rust], cwd=index_repo, env=env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(log_file.read_text(encoding="utf-8"), "")

            # Exercise canonical local stages using the same mock compiler and Cargo.
            (index_repo / "hooks").mkdir(parents=True, exist_ok=True)
            for relative in ("tests/check.py", ".github/workflows/scripts/ci_metadata.py"):
                target = index_repo / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(REPO_ROOT / relative, target)
            shutil.copy2(
                REPO_ROOT / "hooks" / "check-toolchain.sh",
                index_repo / "hooks" / "check-toolchain.sh",
            )
            log_file.write_text("", encoding="utf-8")
            res = run(
                [sys.executable, "-B", "tests/check.py", "fmt", "rustdoc"],
                cwd=index_repo,
                env=env,
            )
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(log_file.read_text(encoding="utf-8").splitlines(), ["fmt", "doc"])

            log_file.write_text("", encoding="utf-8")
            res = run(
                [sys.executable, "-B", "tests/check.py", "rustdoc"],
                cwd=index_repo,
                env=dict(env, MOCK_RUST_VERSION="1.99.0"),
            )
            self.assertNotEqual(res.returncode, 0)
            self.assertEqual(log_file.read_text(encoding="utf-8"), "")

            res = run(
                [sys.executable, "-B", "tests/check.py", "rustdoc"],
                cwd=index_repo,
                env=dict(env, MOCK_CARGO_EXIT="1"),
            )
            self.assertNotEqual(res.returncode, 0)

            # ShellCheck paths containing spaces and glob characters
            shell_repo = fixture / "shell repo [literal]"
            (shell_repo / "hooks").mkdir(parents=True)
            (shell_repo / "symlinks").mkdir(parents=True)
            shell_env = init_fixture_repository(shell_repo)
            shell_env["PATH"] = f"{mock_bin}{os.pathsep}{shell_env.get('PATH', '')}"
            shell_env["HOOK_INPUT_LOG"] = str(log_file)

            (shell_repo / "hooks" / "one file.sh").write_text(
                "#!/bin/sh\nexit 0\n", encoding="utf-8"
            )
            (shell_repo / "hooks" / "glob[script].sh").write_text(
                "#!/bin/sh\nexit 0\n", encoding="utf-8"
            )
            shutil.copy2(shell_repo / "hooks" / "one file.sh", shell_repo / "dotfiles.sh")
            shutil.copy2(
                shell_repo / "hooks" / "one file.sh", shell_repo / "symlinks" / "another file.sh"
            )
            self.assertEqual(
                run(["git", "add", "hooks"], cwd=shell_repo, env=shell_env).returncode, 0
            )

            check_guards = str(REPO_ROOT / "hooks" / "check-ci-guards.sh")
            log_file.write_text("", encoding="utf-8")
            res = run(["sh", check_guards], cwd=shell_repo, env=shell_env)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                sorted(log_file.read_text(encoding="utf-8").splitlines()),
                ["glob[script].sh", "one file.sh"],
            )

            lint_runner = str(REPO_ROOT / ".github" / "workflows" / "scripts" / "check_lint.py")
            log_file.write_text("", encoding="utf-8")
            res = run(
                [sys.executable, "-B", lint_runner, "shell"],
                cwd=shell_repo,
                env=dict(shell_env, DIR=str(shell_repo)),
            )
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertEqual(
                sorted(log_file.read_text(encoding="utf-8").splitlines()),
                ["another file.sh", "dotfiles.sh", "glob[script].sh", "one file.sh"],
            )

            res = run(
                ["sh", check_guards], cwd=shell_repo, env=dict(shell_env, SHELLCHECK_EXIT="1")
            )
            self.assertNotEqual(res.returncode, 0)

            res = run(
                [sys.executable, "-B", lint_runner, "shell"],
                cwd=shell_repo,
                env=dict(shell_env, DIR=str(shell_repo), SHELLCHECK_EXIT="1"),
            )
            self.assertNotEqual(res.returncode, 0)
