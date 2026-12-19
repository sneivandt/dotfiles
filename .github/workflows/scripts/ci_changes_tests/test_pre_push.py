"""Pre-push planning, coordinator, and local check regression tests."""

import contextlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

import ci_metadata as meta

from ci_changes_tests.helpers import (
    PRE_PUSH,
    REPO_ROOT,
    SCRIPTS,
    SCRIPTS_PREFIX,
    classify,
)


def copy_check_runner(root: Path) -> None:
    for relative in ("tests/check.py", SCRIPTS_PREFIX + "ci_metadata.py"):
        target = root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO_ROOT / relative, target)


class PrePushPlanTests(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "linux", "Linux runs Python checks")
    def test_missing_ruff_stops_before_snapshot(self):
        selection = classify(["tests/vim/test_vim_config.py"])
        commands, _ = PRE_PUSH["plan"](selection)
        with (
            patch.dict(os.environ, PATH=""),
            self.assertRaisesRegex(RuntimeError, "install-ruff.sh --local"),
        ):
            PRE_PUSH["execute"](REPO_ROOT, "unused", commands, selection)

    def test_native_docs_reuse_keeps_all_implementation_checks(self):
        selection = classify(["cli/Cargo.toml", "docs/content/reference/cli-reference.md"])
        commands, deferred = PRE_PUSH["plan"](selection)
        reused, remaining = PRE_PUSH["plan"](selection, docs_checked=True)
        expected = [item for item in commands if not item[0].startswith("documentation")]
        self.assertEqual(reused, expected)
        self.assertEqual(remaining, deferred)

    def test_docs_stay_focused_and_rust_adds_platform_checks(self):
        for path in ("README.md", "hooks/pre-commit", SCRIPTS_PREFIX + "check_lint.py"):
            with self.subTest(path=path):
                commands, _ = PRE_PUSH["plan"](classify([path]))
                self.assertEqual(commands[0][2][-2:], [SCRIPTS_PREFIX + "check_docs.py", "links"])
                args = [arg for _, _, command in commands for arg in command]
                self.assertNotIn("npm", args)
                self.assertNotIn("docs", args)
                if path != "README.md":
                    self.assertIn("hook-inputs", args)
        commands, deferred = PRE_PUSH["plan"](classify(["cli/src/main.rs"]))
        flattened = [argument for _, _, command in commands for argument in command]
        for argument in ("test", "rustdoc", "msrv", "hook-inputs", "x86_64-pc-windows-gnu"):
            self.assertIn(argument, flattened)
        self.assertNotIn("mutation", deferred)
        self.assertIn("roundtrip_windows", deferred)
        self.assertFalse(any("up" in command or "rm" in command for _, _, command in commands))

    def test_native_site_receipt_preserves_linux_contracts(self):
        selection = classify(["docs/content/reference/symlinks.md"])
        commands, _ = PRE_PUSH["plan"](selection)
        self.assertEqual(commands[0][2], ["npm", "ci", "--no-audit", "--no-fund"])
        self.assertEqual(commands[1][2][-3:], ["links", "contracts", "site"])
        reused, _ = PRE_PUSH["plan"](selection, docs_checked=True)
        self.assertEqual(reused[0][2][-2:], [SCRIPTS_PREFIX + "check_docs.py", "contracts"])
        self.assertEqual(reused[1:], commands[2:])

    def test_config_and_desktop_select_their_regressions(self):
        commands, _ = PRE_PUSH["plan"](classify(["symlinks/config/quickshell/bar/Bar.qml"]))
        flattened = [argument for _, _, command in commands for argument in command]
        for argument in ("config_drift", "qml", "desktop-python"):
            self.assertIn(argument, flattened)
        self.assertNotIn("clippy", flattened)

    def test_application_fixtures_follow_selected_applications(self):
        for path, expected, absent in (
            ("symlinks/zshrc", "shell-config", "vim-config"),
            ("symlinks/vim/vimrc", "vim-config", "shell-config"),
        ):
            commands, _ = PRE_PUSH["plan"](classify([path]))
            stages = set(next(command for label, _, command in commands if label == "core checks"))
            self.assertIn(expected, stages)
            self.assertNotIn(absent, stages)

    def test_local_plan_tracks_fixture_inputs_without_running_installations(self):
        for path, fixtures in (
            ("conf/systemd-units.toml", {"desktop-hypr"}),
            ("symlinks/config/systemd/user/dotfiles-first-login.service", {"desktop-hypr"}),
            (
                "symlinks/config/systemd/user/xdg-user-directories.service",
                {"desktop-hypr", "shell-config"},
            ),
            ("symlinks/config/user-dirs.dirs", {"shell-config"}),
            ("symlinks/config/git/aliases", {"hooks", "shell-config"}),
            ("symlinks/config/git/config", set()),
        ):
            with self.subTest(path=path):
                commands, _ = PRE_PUSH["plan"](classify([path]))
                args = {arg for _, _, command in commands for arg in command}
                self.assertEqual(args & {"desktop-hypr", "hooks", "shell-config"}, fixtures)
        _, deferred = PRE_PUSH["plan"](classify(["dotfiles.ps1"]))
        self.assertIn("roundtrip_windows", deferred)
        _, hook_deferred = PRE_PUSH["plan"](classify(["hooks/pre-commit"]))
        self.assertNotIn("git_hooks", hook_deferred)

    def test_checker_changes_request_full_ci_without_binary_release(self):
        for path in (
            SCRIPTS_PREFIX + "pre-push.py",
            "tests/check.py",
            "tests/runner.py",
        ):
            with self.subTest(path=path):
                selected = classify([path])
                self.assertTrue(selected["run_rust_checks"])
                self.assertTrue(selected["run_hook_inputs"])
                self.assertTrue(selected["run_desktop_qml"])
                self.assertFalse(selected["run_release"])

    @unittest.skipUnless(sys.platform == "linux", "requires POSIX fixture executables")
    def test_missing_tools_fail_strict_checker(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "cli").mkdir()
            copy_check_runner(root)
            (root / "python3").symlink_to(sys.executable)
            for stage in ("shell", "desktop-hypr", "vim-config"):
                for strict, expected in ((False, 0), (True, 1)):
                    with self.subTest(stage=stage, strict=strict):
                        result = subprocess.run(
                            [
                                sys.executable,
                                "-B",
                                str(root / "tests/check.py"),
                                *(["--strict"] if strict else []),
                                stage,
                            ],
                            env={"PATH": str(root)},
                            text=True,
                            capture_output=True,
                        )
                        self.assertEqual(result.returncode, expected, result.stdout + result.stderr)
                        self.assertIn("SKIP", result.stdout)
                        self.assertNotIn("All requested checks passed", result.stdout)

    def test_runner_strict_mode_fails_on_inner_unittest_skips(self):
        with tempfile.TemporaryDirectory() as temporary:
            tests_dir = Path(temporary)
            (tests_dir / "test_skip.py").write_text(
                "import unittest\n"
                "class SkipCase(unittest.TestCase):\n"
                "    def test_skipped(self):\n"
                "        self.skipTest('missing tool')\n",
                encoding="utf-8",
            )
            runner = str(REPO_ROOT / "tests/runner.py")
            relaxed = subprocess.run(
                [sys.executable, "-B", runner, str(tests_dir)],
                env={k: v for k, v in os.environ.items() if k != "DOTFILES_CHECK_STRICT"},
                text=True,
                capture_output=True,
            )
            self.assertEqual(relaxed.returncode, 0, relaxed.stdout + relaxed.stderr)
            strict_flag = subprocess.run(
                [sys.executable, "-B", runner, "--strict", str(tests_dir)],
                text=True,
                capture_output=True,
            )
            self.assertEqual(strict_flag.returncode, 1)
            self.assertIn("skipped in strict mode", strict_flag.stderr)
            strict_env = subprocess.run(
                [sys.executable, "-B", runner, str(tests_dir)],
                env={**os.environ, "DOTFILES_CHECK_STRICT": "1"},
                text=True,
                capture_output=True,
            )
            self.assertEqual(strict_env.returncode, 1)
            self.assertIn("skipped in strict mode", strict_env.stderr)

    def test_qmllint_stage_is_included_in_linux_lint_group(self):
        self.assertIn("qmllint", meta.LINUX_DEFAULT_STAGES)
        self.assertIn("qmllint", meta.LINUX_LINT_STAGES)

    def test_check_runner_and_pre_push_share_stage_metadata(self):
        check_mod = meta.load_sibling("check", REPO_ROOT / "tests")
        runner = check_mod.Runner(REPO_ROOT, check_mod.Console())
        implemented = set(runner.stage_map())
        self.assertEqual(check_mod.CARGO_PROFILE, meta.CARGO_PROFILE)
        available = set()
        for platform in ("linux", "win32"):
            defaults, optional = meta.platform_check_stages(platform)
            groups = meta.platform_check_groups(platform)
            known = set(defaults) | set(optional)
            available.update(known)
            for group_stages in groups.values():
                self.assertTrue(group_stages)
                self.assertLessEqual(set(group_stages), known)
        self.assertEqual(implemented, available)
        linux_known = set(meta.LINUX_DEFAULT_STAGES) | set(meta.LINUX_OPTIONAL_STAGES)
        for _, stage in meta.PRE_PUSH_FLAG_STAGES:
            self.assertIn(stage, linux_known)
        for stage in meta.LINTER_STAGES.values():
            self.assertIn(stage, linux_known)


class PrePushCoordinatorTests(unittest.TestCase):
    def test_native_docs_only_do_not_run_rust_or_wrappers(self):
        for path in ("README.md", "hooks/pre-commit"):
            commands = PRE_PUSH["windows_plan"](classify([path]))
            self.assertEqual(len(commands), 1)
            self.assertEqual(commands[0][2][-2:], [SCRIPTS_PREFIX + "check_docs.py", "links"])
        commands = PRE_PUSH["windows_plan"](classify(["docs/content/reference/symlinks.md"]))
        self.assertEqual(len(commands), 2)
        self.assertEqual(commands[0][2], ["npm.cmd", "ci", "--no-audit", "--no-fund"])
        self.assertEqual(commands[1][2][-2:], ["links", "site"])
        self.assertEqual(PRE_PUSH["windows_plan"](classify(["README.md"]), docs_checked=True), [])

    def test_native_windows_covers_runtime_without_repeating_linux_only_checks(self):
        selection = classify(["cli/src/main.rs", "dotfiles.ps1"])
        commands = PRE_PUSH["windows_plan"](selection)
        stages = next(command for label, _, command in commands if label == "native Windows checks")
        self.assertEqual(
            stages,
            [
                sys.executable,
                "-B",
                "tests/check.py",
                "--strict",
                "clippy",
                "test",
                "config",
                "powershell",
                "wrapper",
            ],
        )
        flattened = [arg for _, _, command in commands for arg in command]
        for unnecessary in ("fmt", "rustdoc", "audit", "deny", "x86_64-pc-windows-gnu"):
            self.assertNotIn(unnecessary, flattened)

    def test_windows_plan_runs_prompt_without_linux_desktop_script_suites(self):
        desktop_commands = PRE_PUSH["windows_plan"](
            classify(
                [
                    "symlinks/config/hypr/scripts/lock-screen.sh",
                    "symlinks/config/quickshell/helpers/network_helper.py",
                ]
            ),
            docs_checked=True,
        )
        flattened = [arg for _, _, command in desktop_commands for arg in command]
        self.assertNotIn("desktop-hypr", flattened)
        self.assertNotIn("desktop-python", flattened)

        prompt_commands = PRE_PUSH["windows_plan"](
            classify(["symlinks/config/powershell/Microsoft.PowerShell_profile.ps1"]),
            docs_checked=True,
        )
        prompt_args = [arg for _, _, command in prompt_commands for arg in command]
        self.assertIn("prompt", prompt_args)

    def test_windows_receipt_omits_only_redundant_compilation_and_analyzer(self):
        selection = classify(["cli/src/main.rs", "dotfiles.ps1"])
        original, deferred = PRE_PUSH["plan"](selection, docs_checked=True)
        reused, remaining = PRE_PUSH["plan"](selection, docs_checked=True, windows_checked=True)
        expected = [
            (label, directory, [arg for arg in command if arg != "powershell"])
            if label == "core checks"
            else (label, directory, command)
            for label, directory, command in original
            if label != "Windows compilation (no runtime coverage)"
        ]
        self.assertEqual(reused, expected)
        self.assertEqual(remaining, deferred)
        self.assertTrue(any("test" in command for _, _, command in reused))

    def test_wsl_worker_uses_exact_range_and_receipts(self):
        for unavailable in (False, True):
            with (
                self.subTest(unavailable=unavailable),
                patch("shutil.which", return_value="wsl"),
                patch(
                    "subprocess.check_output",
                    return_value="/mnt/c/repo with spaces/pre-push.py\n",
                ) as output,
            ):
                command = PRE_PUSH["wsl_command"](
                    "base-sha", "head-sha", True, npm_tls_unavailable=unavailable
                )
            self.assertEqual(
                command[:5],
                ["wsl", "--exec", "python3", "-B", "/mnt/c/repo with spaces/pre-push.py"],
            )
            receipt = "--npm-tls-unavailable" if unavailable else "--docs-checked"
            self.assertEqual(
                command[5:],
                [
                    "--base",
                    "base-sha",
                    "--head",
                    "head-sha",
                    receipt,
                    "head-sha",
                    "--windows-checked",
                    "head-sha",
                    "--full",
                ],
            )
            self.assertEqual(output.call_args.args[0][:4], ["wsl", "--exec", "wslpath", "-u"])
        with (
            patch("shutil.which", return_value=None),
            self.assertRaisesRegex(RuntimeError, "WSL is unavailable"),
        ):
            PRE_PUSH["wsl_command"]("base", "head", False)

    def test_validation_cache_is_separate_by_checkout_and_platform(self):
        root = Path(tempfile.gettempdir()) / "source checkout"
        cache = PRE_PUSH["target_cache"](root)
        self.assertTrue(
            cache.is_relative_to(Path.home() / ".cache/dotfiles-pre-push" / sys.platform)
        )
        self.assertNotEqual(cache, root / "cli/target")
        self.assertEqual(cache, PRE_PUSH["target_cache"](root))
        self.assertNotEqual(cache, PRE_PUSH["target_cache"](root.with_name("another checkout")))
        other_platform = "linux" if sys.platform == "win32" else "win32"
        with patch.object(sys, "platform", other_platform):
            self.assertNotEqual(cache, PRE_PUSH["target_cache"](root))

    def test_validation_cache_only_clears_its_own_artifacts_under_pressure(self):
        minimum = PRE_PUSH["MIN_CACHE_FREE"]
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stdout(io.StringIO()):
            cache = Path(directory) / "target"
            cache.mkdir()
            (cache / "artifact").touch()
            sibling = cache.with_name("other-build")
            sibling.touch()
            functions = PRE_PUSH["locked_cache"].__wrapped__.__globals__
            with (
                patch.dict(functions, {"free_cache_space": Mock(return_value=minimum)}),
                PRE_PUSH["locked_cache"](cache),
            ):
                self.assertTrue((cache / "artifact").is_file())
                with (
                    self.assertRaisesRegex(RuntimeError, "Could not lock validation cache"),
                    PRE_PUSH["locked_cache"](cache),
                ):
                    self.fail("A second validation obtained the lock")
            with (
                patch.dict(
                    functions, {"free_cache_space": Mock(side_effect=[minimum - 1, minimum])}
                ),
                PRE_PUSH["locked_cache"](cache),
            ):
                self.assertFalse(cache.exists())
                self.assertTrue(sibling.is_file())
            with (
                patch.dict(functions, {"free_cache_space": Mock(return_value=minimum - 1)}),
                self.assertRaisesRegex(RuntimeError, "Free at least 10 GiB"),
                PRE_PUSH["locked_cache"](cache),
            ):
                self.fail("Validation started with insufficient free space")

    def test_cache_preview_does_not_create_or_remove_anything(self):
        with (
            tempfile.TemporaryDirectory() as directory,
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            cache = Path(directory) / "uncreated" / "target"
            PRE_PUSH["cache_status"](cache)
            self.assertIn(str(cache), output.getvalue())
            self.assertFalse(cache.parent.exists())

    def test_explicit_baseline_does_not_query_github(self):
        with (
            patch.dict(
                PRE_PUSH["comparison_base"].__globals__, {"git": lambda *args: "original-sha"}
            ),
            patch("subprocess.check_output") as output,
        ):
            self.assertEqual(
                PRE_PUSH["comparison_base"](".", "original", "head"), ("original-sha", False)
            )
            output.assert_not_called()

    def test_default_baseline_recovers_pending_source_changes(self):
        for remote in (
            "https://github.com/fixture/repository.git",
            "git@github.com:fixture/repository.git",
            "ssh://git@github.com:22/fixture/repository.git",
            "https://user:" + "token" + "@github.com/fixture/repository.git",
        ):
            for conclusion in ("success", "failure", "cancelled", None):
                with self.subTest(remote=remote, conclusion=conclusion):
                    outputs = [json.dumps({"workflow_runs": [{"conclusion": conclusion}]})]
                    if conclusion != "success":
                        outputs.append(
                            json.dumps({"workflow_runs": [{"head_sha": "original-sha"}]})
                        )
                    with (
                        patch.dict(
                            PRE_PUSH["comparison_base"].__globals__,
                            {
                                "git": lambda root, *args, remote=remote: (
                                    remote if args[0] == "remote" else "tip-sha"
                                ),
                            },
                        ),
                        patch("subprocess.check_output", side_effect=outputs) as output,
                        patch("subprocess.run") as run,
                    ):
                        run.return_value.returncode = 0
                        expected = (
                            ("tip-sha", False)
                            if conclusion == "success"
                            else ("original-sha", True)
                        )
                        self.assertEqual(PRE_PUSH["comparison_base"](".", None, "head"), expected)
                        self.assertIn(
                            "repos/fixture/repository/actions/workflows/ci.yml/runs",
                            output.call_args.args[0],
                        )

    def test_missing_or_unverifiable_baseline_fails_closed(self):
        with patch.dict(
            PRE_PUSH["comparison_base"].__globals__,
            {
                "git": lambda root, *args: (
                    "https://github.com/fixture/repository.git" if args[0] == "remote" else "tip"
                ),
            },
        ):
            with (
                patch("subprocess.check_output", return_value='{"workflow_runs": []}'),
                self.assertRaisesRegex(RuntimeError, "No successful CI ancestor"),
            ):
                PRE_PUSH["comparison_base"](".", None, "head")
            with (
                patch(
                    "subprocess.check_output", side_effect=subprocess.CalledProcessError(1, ["gh"])
                ),
                self.assertRaises(subprocess.CalledProcessError),
            ):
                PRE_PUSH["comparison_base"](".", None, "head")

    def test_parse_github_remote_handles_ports_userinfo_and_rejects_invalid_paths(self):
        parse = PRE_PUSH["parse_github_remote"]
        at = "@"
        for remote, expected in (
            ("https://github.com/owner/repo.git", ("github.com", "owner/repo")),
            (f"https://user:pass{at}github.com/owner/repo.git", ("github.com", "owner/repo")),
            (f"https://user{at}github.com:443/owner/repo", ("github.com", "owner/repo")),
            ("ssh://git@github.com:22/owner/repo.git", ("github.com", "owner/repo")),
            (f"ssh://alice{at}ssh.github.com:443/owner/repo", ("ssh.github.com", "owner/repo")),
            ("git@github.com:owner/repo.git", ("github.com", "owner/repo")),
            (f"git{at}ghe.example.com:org/project", ("ghe.example.com", "org/project")),
        ):
            with self.subTest(remote=remote):
                self.assertEqual(parse(remote), expected)

        for invalid in (
            "",
            "/local/path/repo.git",
            "file:///srv/owner/repo.git",
            "https://github.com/only-owner",
            "https://github.com/owner/repo/extra.git",
            "https://github.com//owner/repo.git",
            "https://github.com/owner/.git",
            "https://github.com/owner/..",
            "https://github.com/owner/repo?ref=main",
            "ssh://git@github.com:notaport/owner/repo.git",
            "git@github.com:only-owner",
            "git@github.com:owner/repo/extra.git",
        ):
            with self.subTest(invalid=invalid):
                self.assertIsNone(parse(invalid))

    def test_windows_runs_native_before_linux_and_never_continues_after_failure(self):
        worker = ["fixture-wsl", "--head", "head-sha"]
        for failure in (False, True):
            events = []

            def execute(*args, events=events, failure=failure):
                events.append("native")
                if failure:
                    raise subprocess.CalledProcessError(17, ["fixture-native"])

            def run(command, events=events, **kwargs):
                if command == worker:
                    events.append("linux")

            replacements = {
                "git": lambda root, *args: (
                    str(REPO_ROOT) if "--show-toplevel" in args else "head-sha"
                ),
                "comparison_base": lambda *args: ("base-sha", True),
                "committed_policy": lambda *args: {
                    "changed_paths": lambda *args: ["cli/src/main.rs"],
                    "classify": classify,
                },
                "execute": execute,
                "wsl_command": Mock(return_value=worker),
            }
            # main reads only the committed Cargo rust-version after selection.
            real_git = replacements["git"]
            replacements["git"] = lambda root, *args, real_git=real_git: (
                '[package]\nrust-version = "1.91"\n' if args[0] == "show" else real_git(root, *args)
            )
            with (
                patch.dict(PRE_PUSH["main"].__globals__, replacements),
                patch.object(sys, "platform", "win32"),
                patch.object(
                    sys,
                    "argv",
                    ["pre-push.py"],
                ),
                patch("subprocess.run", side_effect=run),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                if failure:
                    with self.assertRaises(subprocess.CalledProcessError):
                        PRE_PUSH["main"]()
                else:
                    PRE_PUSH["main"]()
            self.assertEqual(events, ["native"] if failure else ["native", "linux"])
            replacements["wsl_command"].assert_called_once_with(
                "base-sha", "head-sha", True, npm_tls_unavailable=False
            )

    def test_tls_receipt_defers_only_docs_and_never_hides_other_failures(self):
        for platform in ("win32", "linux"):
            for failure in (False, True):
                with self.subTest(platform=platform, failure=failure):
                    execute = Mock(
                        side_effect=subprocess.CalledProcessError(17, ["fixture-check"])
                        if failure
                        else None
                    )
                    worker = ["fixture-wsl"]
                    replacements = {
                        "git": lambda root, *args: (
                            '[package]\nrust-version = "1.91"\n'
                            if args[0] == "show"
                            else "head-sha"
                        ),
                        "comparison_base": lambda *args: ("base-sha", False),
                        "committed_policy": lambda *args: {
                            "changed_paths": lambda *args: ["conf/symlinks.toml"],
                            "classify": classify,
                        },
                        "execute": execute,
                        "wsl_command": Mock(return_value=worker),
                    }
                    output = io.StringIO()
                    with (
                        patch.dict(PRE_PUSH["main"].__globals__, replacements),
                        patch.object(sys, "platform", platform),
                        patch.object(
                            sys,
                            "argv",
                            ["pre-push.py", "--npm-tls-unavailable", "head-sha"],
                        ),
                        patch("subprocess.run") as run,
                        contextlib.redirect_stdout(output),
                    ):
                        if failure:
                            with self.assertRaises(subprocess.CalledProcessError):
                                PRE_PUSH["main"]()
                        else:
                            PRE_PUSH["main"]()
                    commands = execute.call_args.args[2]
                    self.assertTrue(commands)
                    self.assertFalse(any("documentation" in label for label, _, _ in commands))
                    self.assertNotIn("docs", [arg for _, _, command in commands for arg in command])
                    self.assertIn("config", [arg for _, _, command in commands for arg in command])
                    self.assertIn("UNAVAILABLE documentation for head-sha", output.getvalue())
                    self.assertNotIn("Selected local checks passed", output.getvalue())
                    self.assertEqual("Local checks completed" in output.getvalue(), not failure)
                    worker_calls = [call for call in run.call_args_list if call.args[0] == worker]
                    self.assertEqual(len(worker_calls), int(platform == "win32" and not failure))
                    if platform == "win32":
                        replacements["wsl_command"].assert_called_once_with(
                            "base-sha",
                            "head-sha",
                            False,
                            npm_tls_unavailable=True,
                        )

    def test_success_and_tls_unavailability_receipts_are_mutually_exclusive(self):
        with (
            patch.object(
                sys,
                "argv",
                [
                    "pre-push.py",
                    "--docs-checked",
                    "head",
                    "--npm-tls-unavailable",
                    "head",
                ],
            ),
            contextlib.redirect_stderr(io.StringIO()),
            self.assertRaises(SystemExit) as error,
        ):
            PRE_PUSH["main"]()
        self.assertEqual(error.exception.code, 2)

    def test_mismatched_receipt_fails_before_executing_checks(self):
        replacements = {
            "git": lambda root, *args: "other-sha" if args[-1] == "old^{commit}" else "head-sha",
            "comparison_base": lambda *args: ("base-sha", False),
            "execute": Mock(),
        }
        for option in ("--docs-checked", "--windows-checked", "--npm-tls-unavailable"):
            with (
                patch.dict(PRE_PUSH["main"].__globals__, replacements),
                patch.object(sys, "platform", "linux"),
                patch.object(sys, "argv", ["pre-push.py", option, "old"]),
                self.assertRaisesRegex(RuntimeError, "exact commit"),
            ):
                PRE_PUSH["main"]()
        replacements["execute"].assert_not_called()


class LocalCheckTests(unittest.TestCase):
    def test_focused_rust_checks_require_a_passing_test_in_the_selected_binary(self):
        module = meta.load_sibling("check", REPO_ROOT / "tests")
        for target, passed, ignored, code, expected in (
            (None, 1, 0, 0, 0),
            ("integration", 2, 0, 0, 0),
            ("integration", 0, 0, 0, 1),
            (None, 0, 1, 0, 1),
            (None, 1, 0, 101, 1),
        ):
            args = ["test", "--filter", "example::"]
            if target:
                args.extend(["--test-target", target])
            output = (
                f"test result: ok. {passed} passed; 0 failed; {ignored} ignored; 1 filtered out\n"
            )
            with (
                self.subTest(target=target, passed=passed, ignored=ignored, code=code),
                patch.object(module.Runner, "check_pinned_toolchain", return_value=True),
                patch.object(
                    subprocess, "run", return_value=Mock(returncode=code, stdout=output)
                ) as run,
                contextlib.redirect_stdout(io.StringIO()) as stdout,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                self.assertEqual(module.main(args), expected)
                command = run.call_args.args[0]
                self.assertIn(target or "--lib", command)
                self.assertIn("example::", command)
                if not passed:
                    self.assertIn("No Rust tests ran", stdout.getvalue())

    def test_missing_metadata_cannot_pass_an_empty_test_group(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "tests").mkdir()
            shutil.copyfile(REPO_ROOT / "tests/check.py", root / "tests/check.py")
            result = subprocess.run(
                [sys.executable, "-B", "tests/check.py", "--strict", "--tests"],
                cwd=root,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("ci_metadata.py", result.stderr)
            self.assertNotIn("All requested checks passed", result.stdout)

    def test_group_and_list_selectors_never_ignore_extra_arguments(self):
        module = meta.load_sibling("check", REPO_ROOT / "tests")
        for selector in ("--tests", "--lint", "--all", "--list"):
            with (
                self.subTest(selector=selector),
                patch.object(module, "Runner") as runner,
                contextlib.redirect_stderr(io.StringIO()) as error,
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(module.main([selector, "--strict", "fmt"]), 2)
                self.assertIn(selector, error.getvalue())
                runner.assert_not_called()

    def test_tool_failures_are_not_optional_tool_skips(self):
        stages = (
            "fmt",
            "clippy",
            "test",
            "rustdoc",
            "config",
            "docs",
            "ci",
            "shell",
            "powershell",
            "python",
            "lua",
            "audit",
            "deny",
            "msrv",
            "qml",
            "hook-inputs",
            "hooks",
            "wrapper",
            "desktop-hypr",
            "desktop-python",
            "shell-config",
            "vim-config",
        )
        with tempfile.TemporaryDirectory(prefix="dotfiles-check-status-") as temporary:
            root = Path(temporary)
            scripts = root / SCRIPTS_PREFIX
            scripts.mkdir(parents=True)
            for rel in (
                "tests/desktop/quickshell/test-desktop-qml.sh",
                "tests/hooks/test_hook_inputs.py",
                "tests/hooks/test_maintenance.py",
                "tests/hooks/test_git_hooks.py",
                "tests/shell/test_shell_config.py",
                "tests/vim/test_vim_config.py",
                "tests/wrapper/test_parity.py",
                "tests/wrapper/test_shell_wrapper_linux.py",
                SCRIPTS_PREFIX + "check-ci-contract.py",
                SCRIPTS_PREFIX + "test_ci_changes.py",
                SCRIPTS_PREFIX + "check_docs.py",
                SCRIPTS_PREFIX + "check_lint.py",
            ):
                target = root / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                if rel.endswith(".sh"):
                    target.write_text(
                        '#!/bin/sh\nexit "$CHECK_STATUS"\n', encoding="utf-8", newline="\n"
                    )
                else:
                    target.write_text(
                        'import os, sys\nsys.exit(int(os.environ["CHECK_STATUS"]))\n',
                        encoding="utf-8",
                        newline="\n",
                    )
            for rel in (
                "tests/desktop/hypr/test_fixture.py",
                "tests/desktop/quickshell/python/test_fixture.py",
            ):
                target = root / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(
                    "import os, unittest\n"
                    "class FixtureTest(unittest.TestCase):\n"
                    "    def test_status(self):\n"
                    "        self.assertEqual(os.environ['CHECK_STATUS'], '0')\n",
                    encoding="utf-8",
                    newline="\n",
                )
            (root / "cli").mkdir()
            (root / "cli/Cargo.toml").write_text(
                '[package]\nrust-version = "1.91"\n',
                encoding="utf-8",
                newline="\n",
            )
            (root / "cli/rust-toolchain.toml").write_text(
                '[toolchain]\nchannel = "1.95.0"\n',
                encoding="utf-8",
                newline="\n",
            )
            copy_check_runner(root)
            shutil.copyfile(REPO_ROOT / "tests/runner.py", root / "tests/runner.py")
            tools = root / "tools"
            tools.mkdir()
            rustc = tools / "rustc"
            rustc.write_text(
                '#!/bin/sh\necho "rustc 1.95.0 (fixture)"\n',
                encoding="utf-8",
                newline="\n",
            )
            rustc.chmod(0o755)
            for name in (
                "cargo",
                "rustup",
                "shellcheck",
                "pwsh",
                "ruff",
                "luacheck",
                "actionlint",
                "qmltestrunner",
                "bash",
                "zsh",
                "fzf",
                "zstd",
                "bat",
                "tmux",
                "vim",
                "nvim",
                "lua",
                "jq",
                "gio",
            ):
                tool = tools / name
                tool.write_text(
                    "#!/bin/sh\n"
                    '[ "${2:-}" = --version ] && exit 0\n'
                    '[ "${4:-}" = --version ] && exit 0\n'
                    '[ "${1:-}" = toolchain ] && exit 0\n'
                    'exit "$CHECK_STATUS"\n',
                    encoding="utf-8",
                    newline="\n",
                )
                tool.chmod(0o755)
            env = os.environ | {
                "PATH": str(tools) + os.pathsep + os.environ["PATH"],
                "DOTFILES_CHECK_STRICT": "0",
            }
            for status in (0, 1, 2, 17):
                with self.subTest(status=status):
                    result = subprocess.run(
                        [sys.executable, "-B", str(root / "tests/check.py"), *stages],
                        env=env | {"CHECK_STATUS": str(status)},
                        capture_output=True,
                        text=True,
                        timeout=120,
                    )
                    self.assertEqual(
                        result.returncode, int(status != 0), result.stdout + result.stderr
                    )
                    self.assertNotIn("SKIP", result.stdout)
                    for stage in stages:
                        self.assertRegex(
                            result.stdout,
                            rf"(?m)^\s+{'PASS' if status == 0 else 'FAIL'} {stage}$",
                        )

    def test_command_start_failures_do_not_pass(self):
        module = meta.load_sibling("check", REPO_ROOT / "tests")
        runner = module.Runner(REPO_ROOT, module.Console())
        with contextlib.redirect_stdout(io.StringIO()):
            status = runner.run_cmd(["dotfiles-fixture-command-that-does-not-exist", "--version"])
        self.assertEqual(status, "FAIL")

    def test_strict_skips_and_env_override(self):
        with tempfile.TemporaryDirectory(prefix="dotfiles-check-strict-") as temporary:
            root = Path(temporary)
            (root / "cli").mkdir()
            copy_check_runner(root)
            empty_path = root / "empty-bin"
            empty_path.mkdir()
            env = os.environ | {"PATH": str(empty_path), "DOTFILES_CHECK_STRICT": "0"}
            for strict, inherited in ((False, False), (True, False), (False, True)):
                with self.subTest(strict=strict, inherited=inherited):
                    result = subprocess.run(
                        [
                            sys.executable,
                            "-B",
                            str(root / "tests/check.py"),
                            *(["--strict"] if strict else []),
                            "fmt",
                        ],
                        env=env | {"DOTFILES_CHECK_STRICT": "1" if inherited else "0"},
                        capture_output=True,
                        text=True,
                        timeout=120,
                    )
                    self.assertEqual(
                        result.returncode,
                        int(strict or inherited),
                        result.stdout + result.stderr,
                    )
                    self.assertIn("SKIP fmt", result.stdout)
                    self.assertNotIn("All requested checks passed", result.stdout)
                    if not (strict or inherited):
                        self.assertIn(
                            "Checks completed with skips; coverage is incomplete.", result.stdout
                        )

    def test_stage_groups_and_windows_native_stages(self):
        module = meta.load_sibling("check", REPO_ROOT / "tests")
        lint_module = meta.load_sibling("check_lint")

        with patch.object(sys, "platform", "win32"):
            default_stages, optional_stages = meta.platform_check_stages()
            self.assertIn("docs", default_stages)
            self.assertIn("ci", default_stages)
            self.assertIn("python", default_stages)
            self.assertIn("prompt", default_stages)
            self.assertIn("wrapper", default_stages)
            self.assertNotIn("shell", default_stages)
            self.assertIn("shell", optional_stages)
            self.assertIn("msrv", optional_stages)
            groups = meta.platform_check_groups()
            self.assertIn("test", groups["--tests"])
            self.assertIn("prompt", groups["--tests"])
            self.assertIn("python", groups["--lint"])
            self.assertIn("powershell", groups["--lint"])

            runner = module.Runner(REPO_ROOT, module.Console())
            with (
                patch.object(runner, "have", return_value=False),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(runner.stage_docs(), "skip")
                self.assertEqual(runner.stage_python(), "skip")

            captured_runner = []

            def fake_run_cmd(argv, *, cwd=None, env=None):
                captured_runner.append((argv, cwd))
                return "pass"

            with (
                patch.object(runner, "have", return_value=True),
                patch.object(runner, "run_cmd", side_effect=fake_run_cmd),
            ):
                self.assertEqual(runner.stage_python(), "pass")
            self.assertEqual(len(captured_runner), 1)
            self.assertEqual(
                captured_runner[0][0],
                [
                    sys.executable,
                    "-B",
                    str(SCRIPTS / "check_lint.py"),
                    "--root",
                    str(REPO_ROOT),
                    "python",
                ],
            )

        captured_lint = []

        def fake_lint_run(argv, *, cwd):
            captured_lint.append((argv, cwd))
            return 0

        with patch.object(lint_module, "_run", side_effect=fake_lint_run):
            self.assertEqual(lint_module.check_python(REPO_ROOT), 0)
        self.assertEqual(len(captured_lint), 2)
        check_argv, check_cwd = captured_lint[0]
        fmt_argv, fmt_cwd = captured_lint[1]
        config = str(REPO_ROOT / ".github/linters/ruff.toml")
        self.assertEqual(check_argv[:4], ["ruff", "check", "--config", config])
        self.assertEqual(check_argv[4], "--")
        self.assertIn(str(REPO_ROOT), check_argv[5:])
        self.assertIn(str(REPO_ROOT / "symlinks/local/bin/code-insiders"), check_argv[5:])
        self.assertEqual(check_cwd, REPO_ROOT)
        self.assertEqual(fmt_argv[:5], ["ruff", "format", "--check", "--config", config])
        self.assertEqual(fmt_argv[5], "--")
        self.assertEqual(fmt_argv[6:], check_argv[5:])
        self.assertEqual(fmt_cwd, REPO_ROOT)
