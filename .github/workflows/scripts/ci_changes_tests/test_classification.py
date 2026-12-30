"""Change-classification regression tests."""

from pathlib import Path
import subprocess
import sys
import unittest

from ci_changes_tests.helpers import (
    LINUX,
    POLICY,
    REPO_ROOT,
    SCRIPTS,
    SCRIPTS_PREFIX,
    WINDOWS,
    classify,
)


class ClassificationTests(unittest.TestCase):
    def test_exact_job_selection(self):
        config = {"validate_config", "config_drift", "build_linux"}
        profiles = config | {
            "profile_linux",
            "profile_windows",
            "roundtrip_linux",
            "roundtrip_windows",
            "build_windows",
        }
        rust = {"rust_checks", "rust_fmt", "build_linux", "build_windows"}
        desktop_scripts = {"desktop_scripts", "lock"}
        cases = [
            ("README.md", set()),
            ("tests/desktop/quickshell/test_desktop_session.py", {"desktop_qml", "lint"}),
            ("docs/content/development/testing.md", {"docs_site", "docs_contracts"}),
            ("docs/.vitepress/config.mts", {"docs_site"}),
            ("docs/package-lock.json", {"docs_site", "lint"}),
            ("docs/.vitepress/theme/style.css", {"docs_site"}),
            (".github/workflows/pages.yml", {"docs_site", "lint"}),
            (".agents/skills/ci-cd-patterns/SKILL.md", set()),
            (".agents/skills/skill-maintenance/scripts/check_skills.py", {"lint"}),
            ("cli/README.md", set()),
            ("symlinks/vim/README.md", set()),
            (".github/dependabot.yml", {"lint"}),
            (".github/workflows/dependency-security.yml", {"audit", "deny", "lint"}),
            (".vscode/settings.json", {"lint"}),
            (".codex/config.toml", {"lint"}),
            ("LICENSE", set()),
            (
                "cli/src/main.rs",
                rust
                | profiles
                | {
                    "app_tests",
                    "app_windows",
                    "wrapper_linux",
                    "wrapper_windows",
                    "release",
                },
            ),
            (
                "cli/src/domains/ai/apm/scripts/workflow_autopilot.py",
                rust
                | profiles
                | {
                    "app_tests",
                    "app_windows",
                    "wrapper_linux",
                    "wrapper_windows",
                    "release",
                    "apm",
                    "apm_windows",
                    "lint",
                },
            ),
            ("cli/tests/config_drift.rs", rust),
            ("cli/tests/common/fixtures/data.toml", rust | {"lint"}),
            (
                "cli/Cargo.lock",
                rust
                | profiles
                | {
                    "app_tests",
                    "app_windows",
                    "wrapper_linux",
                    "wrapper_windows",
                    "audit",
                    "deny",
                    "release",
                },
            ),
            (
                "cli/build.rs",
                rust
                | profiles
                | {
                    "app_tests",
                    "app_windows",
                    "wrapper_linux",
                    "wrapper_windows",
                    "release",
                },
            ),
            ("cli/rustfmt.toml", {"rust_fmt", "lint"}),
            ("cli/deny.toml", {"deny", "lint"}),
            (".github/linters/ruff.toml", {"lint"}),
            (".github/linters/luacheckrc", {"lint"}),
            (LINUX + "install-ruff.sh", {"lint"}),
            (LINUX + "install-luacheck.sh", {"lint"}),
            (SCRIPTS_PREFIX + "check-structured-files.py", {"lint"}),
            (SCRIPTS_PREFIX + "check_lint.py", {"lint", "hook_inputs"}),
            ("conf/packages.toml", profiles | {"app_tests", "app_windows", "lint"}),
            ("packages/apm/PKGBUILD", config | {"rust_checks", "lint", "apm", "roundtrip_linux"}),
            (
                "packages/apm/release.json",
                config | {"rust_checks", "lint", "apm", "roundtrip_linux"},
            ),
            (
                "packages/example/example.install",
                config | {"rust_checks", "lint", "roundtrip_linux"},
            ),
            (
                "packages/powershell/package.install",
                config | {"rust_checks", "lint", "roundtrip_linux", "app_tests"},
            ),
            (
                "symlinks/apm/config/base.yml",
                config | {"apm", "apm_windows", "build_windows", "lint"},
            ),
            (
                "symlinks/apm/plugins/dot-skill/.apm/skills/example/SKILL.md",
                config | {"apm", "apm_windows", "build_windows"},
            ),
            (
                "tests/integration/test_apm.py",
                {"apm", "apm_windows", "validate_config", "build_linux", "build_windows", "lint"},
            ),
            (WINDOWS + "Install-Apm.ps1", {"apm_windows", "build_windows", "lint"}),
            (".gitignore", set()),
            ("conf/agent-settings.toml", profiles | {"lint"}),
            ("conf/chmod.toml", profiles | {"rust_checks", "lint"}),
            ("conf/system-files.toml", profiles | {"rust_checks", "lint"}),
            ("conf/systemd-units.toml", profiles | desktop_scripts | {"lint"}),
            ("system/pam.d/login", config | {"profile_linux", "roundtrip_linux", "rust_checks"}),
            (
                "system/wsl.conf",
                config | {"profile_linux", "roundtrip_linux", "rust_checks", "app_tests"},
            ),
            ("symlinks/ssh/config", config | {"app_tests"}),
            ("symlinks/config/pacman/makepkg.conf", config | {"app_tests", "lint"}),
            ("symlinks/config/fontconfig/fonts.conf", config | {"lint"}),
            ("symlinks/config/nuget/nuget.config", config | {"lint"}),
            (
                "symlinks/local/share/applications/GitHub Copilot.desktop",
                config | desktop_scripts | {"app_tests"},
            ),
            ("symlinks/config/hyprland-mimeapps.list", config | desktop_scripts),
            ("symlinks/config/fuzzel/fuzzel.ini", config | {"desktop_qml"}),
            ("symlinks/config/alacritty/alacritty.toml", config | {"desktop_qml", "lint"}),
            ("symlinks/config/lazygit/config.yml", config | {"desktop_qml", "lint"}),
            ("symlinks/config/btop/btop.conf", config | {"desktop_qml"}),
            ("symlinks/config/mako/config", config | {"desktop_qml"}),
            ("symlinks/config/gammastep/config.ini", config | {"desktop_qml"}),
            ("symlinks/config/hypr/hyprpaper.conf", config | {"desktop_qml"}),
            ("symlinks/config/git/config", config | {"app_tests", "app_windows", "build_windows"}),
            (
                "symlinks/config/git/aliases",
                config | {"git_hooks", "app_tests", "app_windows", "build_windows"},
            ),
            ("symlinks/config/git/ignore", config | {"app_tests", "app_windows", "build_windows"}),
            ("symlinks/config/git/windows", config | {"app_tests", "app_windows", "build_windows"}),
            (
                "symlinks/config/git/windows-desktop",
                config | {"app_tests", "app_windows", "build_windows"},
            ),
            ("symlinks/config/tmux/tmux.conf", config | {"app_tests"}),
            ("symlinks/config/readline/inputrc", config | {"app_tests"}),
            ("symlinks/vim/init.vim", config | {"app_tests"}),
            ("symlinks/config/zsh/prompt.zsh", config | {"app_tests", "lint"}),
            ("symlinks/zshrc", config | {"app_tests", "lint"}),
            ("symlinks/config/zsh/functions/ff", config | {"app_tests", "lint"}),
            ("symlinks/config/bash/prompt.bash", config | {"app_tests", "lint"}),
            ("symlinks/bash_profile", config | {"app_tests", "lint"}),
            ("symlinks/bashrc", config | {"app_tests", "lint"}),
            (
                "symlinks/local/bin/code-insiders",
                config | desktop_scripts | {"rust_checks", "app_tests", "lint"},
            ),
            (
                "symlinks/config/shell/code-insiders.sh",
                config | desktop_scripts | {"app_tests", "lint"},
            ),
            ("symlinks/config/powershell/Module.psd1", config | {"lint", "prompt"}),
            ("symlinks/config/powershell/complete-script.ps1", config | {"app_tests", "lint"}),
            ("symlinks/config/wgetrc", config | {"app_tests"}),
            ("symlinks/config/user-dirs.dirs", config | {"app_tests"}),
            (
                "symlinks/config/uwsm/env-hyprland.d/session.sh",
                config | desktop_scripts | {"app_tests", "lint"},
            ),
            (
                "symlinks/config/uwsm/env-hyprland.d/qt-style.sh",
                config | desktop_scripts | {"lint"},
            ),
            ("symlinks/config/uwsm/env-hyprland.d/future.sh", config | desktop_scripts | {"lint"}),
            ("symlinks/config/uwsm/env-hyprland.d/nested/other.sh", config | {"lint"}),
            ("symlinks/config/uwsm/env-hyprland.d/other.conf", config),
            (
                "symlinks/config/hypr/conf/env.lua",
                config | desktop_scripts | {"desktop_qml", "lint"},
            ),
            (
                "symlinks/config/hypr/conf/appearance.lua",
                config | {"desktop_scripts", "lock", "desktop_qml", "lint"},
            ),
            (
                "symlinks/config/hypr/conf/resize-on-border.lua",
                config | {"desktop_scripts", "lock", "desktop_qml", "lint"},
            ),
            ("symlinks/config/hypr/hyprland.lua", config | {"desktop_qml", "lint"}),
            ("symlinks/config/hypr/hyprlock.conf", config | {"desktop_qml"}),
            ("tests/shell/Test-Prompt.ps1", {"lint", "prompt"}),
            (
                "symlinks/config/hypr/scripts/lock-screen.sh",
                config | {"lint", "desktop_scripts", "lock"},
            ),
            ("tests/desktop/hypr/test_lock_screen.py", {"desktop_scripts", "lock", "lint"}),
            (
                "tests/fixtures/legacy_code_insiders.py",
                {"desktop_scripts", "lock", "app_tests", "build_linux", "lint"},
            ),
            (
                "symlinks/config/hypr/hypridle.conf",
                config | {"desktop_scripts", "lock", "desktop_qml"},
            ),
            (
                "symlinks/config/quickshell/helpers/network_helper.py",
                config | {"desktop_scripts", "desktop_python", "desktop_qml", "lint"},
            ),
            (
                "symlinks/config/quickshell/helpers/stocks.py",
                config | {"desktop_scripts", "desktop_python", "desktop_qml", "lint"},
            ),
            (
                "tests/desktop/quickshell/python/test_stocks.py",
                {"desktop_scripts", "desktop_python", "lint"},
            ),
            (
                "symlinks/config/hypr/scripts/screenshot.sh",
                config | {"lint", "desktop_scripts", "lock"},
            ),
            (
                "symlinks/config/hypr/scripts/choose-editor.sh",
                config | {"lint", "desktop_scripts", "lock"},
            ),
            ("dotfiles.sh", {"lint", "wrapper_linux", "build_linux"}),
            ("dotfiles.ps1", {"lint", "wrapper_windows", "roundtrip_windows", "build_windows"}),
            ("hooks/pre-commit", {"lint", "git_hooks", "hook_inputs"}),
            ("hooks/sensitive-patterns.ini", {"git_hooks", "hook_inputs"}),
            (SCRIPTS_PREFIX + "check_docs.py", {"lint", "docs_site", "docs_contracts"}),
            (SCRIPTS_PREFIX + "check-doc-links.py", {"lint"}),
            (SCRIPTS_PREFIX + "check-doc-site.py", {"docs_site", "lint"}),
            (SCRIPTS_PREFIX + "doc_site_parser.py", {"docs_site", "lint"}),
            (SCRIPTS_PREFIX + "doc_site_structure.py", {"docs_site", "lint"}),
            (SCRIPTS_PREFIX + "docs-publication-base.py", {"docs_site", "lint"}),
            (LINUX + "install-actionlint.sh", {"lint"}),
            ("tests/desktop/quickshell/test-desktop-qml.sh", {"lint", "desktop_qml"}),
            (
                "symlinks/config/quickshell/bar/Bar.qml",
                config | {"desktop_scripts", "desktop_python", "desktop_qml"},
            ),
            (
                "symlinks/config/quickshell/lib/Theme.js",
                config | {"desktop_scripts", "desktop_python", "desktop_qml"},
            ),
            (
                "tests/desktop/quickshell/python/test_network_helper.py",
                {"desktop_scripts", "desktop_python", "lint"},
            ),
            ("tests/desktop/quickshell/qml/mocks/Quickshell/Io/qmldir", {"desktop_qml"}),
            (
                "tests/desktop/quickshell/qml/fixtures/Network.js",
                {"desktop_scripts", "desktop_python", "desktop_qml"},
            ),
            ("tests/vim/test_vim_config.py", {"app_tests", "build_linux", "lint"}),
            (
                "tests/integration/test-arch-acceptance.sh",
                {"roundtrip_linux", "build_linux", "lint"},
            ),
            (
                "tests/integration/test_arch_packages.py",
                {"roundtrip_linux", "build_linux", "lint"},
            ),
            ("tests/desktop/quickshell/test-desktop-session.sh", {"desktop_qml", "lint"}),
            (
                "tests/integration/test_install_uninstall.py",
                {"roundtrip_linux", "roundtrip_windows", "build_linux", "build_windows", "lint"},
            ),
            ("tests/wrapper/Test-ShellWrapper.ps1", {"wrapper_windows", "build_windows", "lint"}),
            (
                "tests/wrapper/windows/Test-Bootstrap.ps1",
                {"wrapper_windows", "build_windows", "lint"},
            ),
            ("tests/wrapper/linux/test_bootstrap.py", {"wrapper_linux", "build_linux", "lint"}),
            (
                "tests/integration/test_git.py",
                {"app_tests", "app_windows", "build_linux", "build_windows", "lint"},
            ),
            ("tests/integration/test_bash.py", {"app_tests", "build_linux", "lint"}),
            ("tests/integration/test_zsh.py", {"app_tests", "build_linux", "lint"}),
            ("tests/integration/test_vim.py", {"app_tests", "build_linux", "lint"}),
            ("tests/integration/test_nvim.py", {"app_tests", "build_linux", "lint"}),
            (
                "tests/hooks/hook_inputs_tests/test_allowlists.py",
                {"hook_inputs", "build_linux", "lint"},
            ),
            (
                "tests/hooks/git_hook_tests/test_sensitive_scan.py",
                {"git_hooks", "lint"},
            ),
            ("tests/hooks/test_git_hooks.py", {"git_hooks", "lint"}),
            (
                "symlinks/config/git/templates/hooks/post-rewrite",
                config
                | {"app_tests", "app_windows", "build_windows", "git_hooks", "lint", "rust_checks"},
            ),
            (
                "symlinks/config/git/templates/hooks.local/pre-push",
                config
                | {"app_tests", "app_windows", "build_windows", "git_hooks", "lint", "rust_checks"},
            ),
            (
                "symlinks/config/systemd/user/clean-home-tmp.service",
                config | desktop_scripts | {"git_hooks", "desktop_qml"},
            ),
            (
                "symlinks/config/systemd/user/clean-screenshots.service",
                config | desktop_scripts | {"git_hooks", "desktop_qml"},
            ),
            (
                "symlinks/config/systemd/user/dotfiles-first-login.service",
                config | desktop_scripts | {"desktop_qml", "rust_checks", "roundtrip_linux"},
            ),
            (
                "symlinks/config/systemd/user/xdg-user-directories.service",
                config | desktop_scripts | {"desktop_qml", "app_tests"},
            ),
            (
                "symlinks/config/powershell/Microsoft.PowerShell_profile.ps1",
                config | {"prompt", "roundtrip_windows", "build_windows", "lint"},
            ),
            (
                "symlinks/AppData/Local/Packages/Microsoft.WindowsTerminal_8wekyb3d8bbwe/LocalState/settings.json",
                config | {"roundtrip_windows", "build_windows", "lint"},
            ),
            (
                "symlinks/config/systemd/user/quickshell.service",
                config | desktop_scripts | {"desktop_qml"},
            ),
            ("symlinks/config/systemd/user/clean-home-tmp.timer", config | {"desktop_qml"}),
            ("tests/hooks/test_maintenance.py", {"git_hooks", "lint"}),
            ("tests/integration/test-nvim-lock.lua", {"app_tests", "build_linux", "lint"}),
            ("tests/vim/test-nvim-config.lua", {"app_tests", "build_linux", "lint"}),
            ("tests/shell/test_shell_config.py", {"app_tests", "build_linux", "lint"}),
            (
                "tests/shell/shell_config_tests/test_profile_and_env.py",
                {"app_tests", "build_linux", "lint"},
            ),
            ("tests/hooks/test_hook_inputs.py", {"hook_inputs", "build_linux", "lint"}),
            (
                "tests/wrapper/parity-contract.json",
                {"wrapper_linux", "wrapper_windows", "build_linux", "build_windows", "lint"},
            ),
            (
                "tests/wrapper/test_parity.py",
                {"wrapper_linux", "wrapper_windows", "build_linux", "build_windows", "lint"},
            ),
            (SCRIPTS_PREFIX + "shellcheck.sh", {"lint"}),
            (SCRIPTS_PREFIX + "psscriptanalyzer.ps1", {"lint"}),
            (SCRIPTS_PREFIX + "check-ci-contract.py", {"lint"}),
            (SCRIPTS_PREFIX + "ci_contract_pages.py", {"lint"}),
            (SCRIPTS_PREFIX + "ci_contract_mutations.py", {"lint"}),
            (SCRIPTS_PREFIX + "workflow_yaml.py", {"lint"}),
            (SCRIPTS_PREFIX + "test_ci_changes.py", {"lint"}),
            (SCRIPTS_PREFIX + "ci_changes_tests/test_classification.py", {"lint"}),
            (SCRIPTS_PREFIX + "select-mutations.py", {"lint"}),
            (SCRIPTS_PREFIX + "run-mutations.py", {"lint"}),
            (SCRIPTS_PREFIX + "report-mutations.py", {"lint"}),
            (".github/workflows/mutation.yml", {"lint"}),
            (SCRIPTS_PREFIX + "release_inputs.py", {"release", "lint"}),
            (".github/workflows/release.yml", {"release", "lint"}),
            (LINUX + "classify-release.sh", {"release", "lint"}),
            (LINUX + "release-tag.sh", {"release", "lint"}),
        ]
        for path, expected in cases:
            with self.subTest(path=path):
                outputs = classify([path])
                selected = {name.removeprefix("run_") for name in POLICY["FLAGS"] if outputs[name]}
                self.assertEqual(selected, expected | {"docs_checks"})

    def test_site_and_contract_inputs_are_independent(self):
        for path, site, contracts in (
            ("AGENTS.md", False, False),
            (".agents/skills/example/scripts/check.py", False, False),
            ("docs/content/reference/task-reference.md", True, True),
            ("docs/public/favicon.svg", True, False),
            ("docs/tests/browser/site.spec.ts", True, False),
            ("cli/src/embedded.md", False, False),
            ("cli/tests/docs_contracts.rs", False, False),
            (".cargo/config.toml", False, False),
            ("rust-toolchain.toml", False, False),
            ("conf/packages.toml", False, False),
        ):
            with self.subTest(path=path):
                selected = classify([path])
                self.assertEqual(selected["run_docs_site"], site)
                self.assertEqual(selected["run_docs_contracts"], contracts)
                self.assertTrue(selected["run_docs_checks"])

    def test_guide_contracts_run_once_even_with_full_rust_coverage(self):
        guide = "docs/content/reference/task-reference.md"
        for paths, full in (([guide, "cli/src/main.rs"], False), ([guide], True)):
            with self.subTest(paths=paths, full=full):
                selected = classify(paths, full=full)
                self.assertTrue(selected["run_docs_site"])
                self.assertTrue(selected["run_build_linux"])
                self.assertTrue(selected["run_rust_checks"])
                self.assertFalse(selected["run_docs_contracts"])

    def test_full_ci_and_empty_diff(self):
        for path in (
            ".github/workflows/ci.yml",
            ".gitattributes",
            SCRIPTS_PREFIX + "ci_metadata.py",
            SCRIPTS_PREFIX + "classify-ci-changes.py",
            "unknown-build-input",
        ):
            with self.subTest(path=path):
                outputs = classify([path])
                skipped = {name for name in POLICY["FLAGS"] if not outputs[name]}
                self.assertEqual(skipped - {"run_release"}, {"run_docs_contracts"})
                self.assertEqual(outputs["run_release"], path == "unknown-build-input")
        self.assertFalse(classify([], full=True)["run_release"])
        self.assertEqual(
            {name for name in POLICY["FLAGS"] if classify([])[name]}, {"run_docs_checks"}
        )

    def test_matrices_and_mixed_changes(self):
        cases = [
            (["dotfiles.sh"], ["ShellCheck"], []),
            (["dotfiles.ps1"], ["PSScriptAnalyzer"], []),
            (["dotfiles.sh", "dotfiles.ps1"], ["ShellCheck", "PSScriptAnalyzer"], []),
            (["symlinks/config/git/config"], [], ["git"]),
            (["symlinks/config/git/aliases"], [], ["git", "zsh"]),
            (["symlinks/config/git/windows"], [], ["git", "zsh"]),
            (["symlinks/config/user-dirs.dirs"], [], ["zsh"]),
            (["symlinks/config/systemd/user/xdg-user-directories.service"], [], ["zsh"]),
            (["symlinks/vim/init.vim"], [], ["vim", "nvim"]),
            (["tests/integration/test_vim.py"], ["Python (Ruff)"], ["vim"]),
            (["tests/integration/test_nvim.py"], ["Python (Ruff)"], ["nvim"]),
            (["tests/integration/test_git.py"], ["Python (Ruff)"], ["git"]),
            (["tests/integration/test_bash.py"], ["Python (Ruff)"], ["bash"]),
            (["tests/integration/test_zsh.py"], ["Python (Ruff)"], ["zsh"]),
            (["tests/vim/test-nvim-config.lua"], ["Lua (Luacheck)"], ["nvim"]),
            (["tests/shell/test_shell_config.py"], ["Python (Ruff)"], ["zsh"]),
            (
                [".github/linters/ruff.toml"],
                ["Python (Ruff)", "Structured files (JSON/TOML/YAML/XML)"],
                [],
            ),
            ([".vscode/settings.json"], ["Structured files (JSON/TOML/YAML/XML)"], []),
            (
                ["symlinks/config/fontconfig/fonts.conf"],
                ["Structured files (JSON/TOML/YAML/XML)"],
                [],
            ),
            (
                ["symlinks/config/nuget/nuget.config"],
                ["Structured files (JSON/TOML/YAML/XML)"],
                [],
            ),
            (["symlinks/config/pacman/makepkg.conf"], ["ShellCheck"], ["zsh"]),
            (["symlinks/local/bin/code-insiders"], ["Python (Ruff)"], ["zsh"]),
            (["symlinks/config/shell/code-insiders.sh"], ["ShellCheck"], ["bash", "zsh"]),
            ([".github/linters/luacheckrc"], ["Lua (Luacheck)"], []),
            (["symlinks/bashrc", "symlinks/config/wgetrc"], ["ShellCheck"], ["bash", "zsh"]),
            (["symlinks/config/bash/prompt.bash"], ["ShellCheck"], ["bash", "zsh"]),
            (["packages/example/example.install"], ["ShellCheck"], []),
            (["packages/powershell/package.install"], ["ShellCheck"], ["zsh"]),
            (["symlinks/config/powershell/Module.psd1"], ["PSScriptAnalyzer"], []),
            (["symlinks/config/powershell/complete-script.ps1"], ["PSScriptAnalyzer"], ["zsh"]),
            (
                [".agents/skills/skill-maintenance/scripts/check_skills.py"],
                ["Python (Ruff)"],
                [],
            ),
            ([".github/workflows/pages.yml"], ["Structured files (JSON/TOML/YAML/XML)"], []),
            ([".codex/config.toml"], ["Structured files (JSON/TOML/YAML/XML)"], []),
            (
                ["symlinks/config/zsh/prompt.zsh", "symlinks/config/git/config"],
                ["Zsh syntax"],
                ["git", "zsh"],
            ),
        ]
        for paths, linters, apps in cases:
            with self.subTest(paths=paths):
                outputs = classify(paths)
                self.assertEqual(
                    [item["name"] for item in outputs["lint_matrix"]["include"]], linters
                )
                self.assertEqual(
                    [item["application"] for item in outputs["app_matrix"]["include"]], apps
                )
                self.assertEqual(outputs["run_lint"], bool(linters))
                self.assertEqual(outputs["run_app_tests"], bool(apps))
        self.assertFalse(
            classify(["docs/content/guides/quickstart.md", "dotfiles.sh"])["docs_only"]
        )
        self.assertTrue(classify(["docs/content/guides/quickstart.md", "AGENTS.md"])["docs_only"])

    def test_editor_matrices_include_plugin_free_regressions(self):
        matrix = classify(["symlinks/vim/vimrc"])["app_matrix"]["include"]
        self.assertEqual({entry["application"] for entry in matrix}, {"vim", "nvim"})
        for entry in matrix:
            self.assertEqual(entry["config_script"], "tests/vim/test_vim_config.py")
            self.assertEqual(entry["config_args"], f"--editor {entry['application']}")

    def test_shell_matrix_installs_extraction_and_preview_tools(self):
        matrix = classify(["symlinks/config/zsh/functions/extract"])["app_matrix"]["include"]
        self.assertEqual(len(matrix), 1)
        self.assertEqual(matrix[0]["application"], "zsh")
        self.assertIn("libarchive-tools", matrix[0]["packages"].split())
        self.assertIn("bat", matrix[0]["packages"].split())
        self.assertIn("zstd", matrix[0]["packages"].split())

    def test_uwsm_session_script_selects_shell_config_job(self):
        outputs = classify(["symlinks/config/uwsm/env-hyprland.d/session.sh"])
        self.assertTrue(outputs["run_app_tests"])
        self.assertEqual(
            [item["application"] for item in outputs["app_matrix"]["include"]],
            ["zsh"],
        )
        self.assertTrue(outputs["run_lint"])
        self.assertEqual(
            [item["name"] for item in outputs["lint_matrix"]["include"]],
            ["ShellCheck"],
        )
        self.assertTrue(outputs["run_build_linux"])
        self.assertTrue(outputs["run_validate_config"])
        self.assertTrue(outputs["run_config_drift"])

    def test_code_insiders_wrapper_selects_shell_launcher_and_rust_checks(self):
        outputs = classify(["symlinks/local/bin/code-insiders"])
        self.assertTrue(outputs["run_app_tests"])
        self.assertEqual(
            [item["application"] for item in outputs["app_matrix"]["include"]],
            ["zsh"],
        )
        self.assertTrue(outputs["run_desktop_scripts"])
        self.assertTrue(outputs["run_lock"])
        self.assertTrue(outputs["run_rust_checks"])
        self.assertTrue(outputs["run_build_linux"])
        self.assertTrue(outputs["run_validate_config"])
        self.assertTrue(outputs["run_config_drift"])

    def test_binary_inputs(self):
        for path in (
            "cli/src/main.rs",
            "cli/src/data.json",
            "cli/src/embedded.md",
            "cli/build.rs",
            "cli/.cargo/config.toml",
            "cli/rust-toolchain.toml",
            "cli/Cargo.toml",
            ".cargo/config.toml",
            "rust-toolchain.toml",
        ):
            with self.subTest(path=path):
                self.assertTrue(classify([path])["run_release"])
        for path in (
            "cli/tests/integration/up_command.rs",
            "cli/benches/fixture.json",
            "cli/deny.toml",
            "cli/rustfmt.toml",
            "cli/README.md",
            "dotfiles.sh",
            "conf/symlinks.toml",
            "symlinks/bashrc",
            "packages/apm/PKGBUILD",
            "packages/apm/release.json",
        ):
            with self.subTest(path=path):
                self.assertFalse(classify([path])["run_release"])

    def test_mixed_selection_is_order_independent_and_never_drops_work(self):
        paths = [
            "cli/tests/config_drift.rs",
            "dotfiles.sh",
            "dotfiles.ps1",
            "symlinks/config/git/config",
            "symlinks/config/zsh/prompt.zsh",
            "symlinks/config/quickshell/bar/Bar.qml",
            "README.md",
        ]
        expected = classify(paths)
        for ordered in (list(reversed(paths)), paths[3:] + paths[:3], paths + paths):
            with self.subTest(paths=ordered):
                self.assertEqual(classify(ordered), expected)
        for flag in POLICY["FLAGS"]:
            self.assertEqual(
                expected[flag],
                any(classify([path])[flag] for path in paths),
                flag,
            )
        self.assertEqual(
            [entry["application"] for entry in expected["app_matrix"]["include"]],
            ["git", "zsh"],
        )
        self.assertEqual(
            [entry["name"] for entry in expected["lint_matrix"]["include"]],
            ["ShellCheck", "Zsh syntax", "PSScriptAnalyzer"],
        )
        self.assertFalse(expected["docs_only"])

    def test_ci_metadata_cli_and_ruff_inputs(self):
        repo = REPO_ROOT
        meta = SCRIPTS / "ci_metadata.py"
        sample = (
            b"\0".join(
                [
                    b"hooks/pre-commit",
                    b"packages/demo/PKGBUILD",
                    b"symlinks/local/bin/code-insiders",
                    b"scripts/tool.py",
                    b"scripts/check.ps1",
                    b"symlinks/config/hypr/hyprland.lua",
                    b".github/workflows/ci.yml",
                    b"README.md",
                ]
            )
            + b"\0"
        )
        expected = {
            "shell": [b"hooks/pre-commit", b"packages/demo/PKGBUILD"],
            "powershell": [b"scripts/check.ps1"],
            "python": [b"symlinks/local/bin/code-insiders", b"scripts/tool.py"],
            "lua": [b"symlinks/config/hypr/hyprland.lua"],
            "workflows": [b".github/workflows/ci.yml"],
        }
        for category, want in expected.items():
            with self.subTest(category=category):
                filtered = subprocess.run(
                    [sys.executable, "-B", str(meta), "filter-linter", category],
                    input=sample,
                    stdout=subprocess.PIPE,
                    check=True,
                )
                self.assertEqual([item for item in filtered.stdout.split(b"\0") if item], want)
                has_match = subprocess.run(
                    [sys.executable, "-B", str(meta), "has-linter", category],
                    input=sample,
                    check=False,
                )
                self.assertEqual(has_match.returncode, 0)
                no_match = subprocess.run(
                    [sys.executable, "-B", str(meta), "has-linter", category],
                    input=b"README.md\0",
                    check=False,
                )
                self.assertEqual(no_match.returncode, 1)

        guard_samples = {
            "config": b"conf/packages.toml\0",
            "dependency": b"cli/Cargo.lock\0",
            "wrapper-parity": b"dotfiles.ps1\0",
            "wrapper-linux": b"dotfiles.sh\0",
            "release-workflow": b".github/workflows/release.yml\0",
            "ci-contract": b".github/workflows/ci.yml\0",
            "doc-links": b"README.md\0",
            "skills": b".agents/skills/example/SKILL.md\0",
        }
        for category, guard_input in guard_samples.items():
            with self.subTest(guard=category):
                hit = subprocess.run(
                    [sys.executable, "-B", str(meta), "has-guard", category],
                    input=guard_input,
                    check=False,
                )
                self.assertEqual(hit.returncode, 0)
                miss = subprocess.run(
                    [sys.executable, "-B", str(meta), "has-guard", category],
                    input=b"unrelated/file.txt\0",
                    check=False,
                )
                self.assertEqual(miss.returncode, 1)

        classified = subprocess.run(
            [sys.executable, "-B", str(meta), "classify-staged"],
            input=sample,
            stdout=subprocess.PIPE,
            check=True,
        )
        self.assertEqual(
            classified.stdout.decode().splitlines(),
            [
                "guard:ci-contract",
                "guard:config",
                "guard:doc-links",
                "linter:lua",
                "linter:powershell",
                "linter:python",
                "linter:shell",
                "linter:structured",
                "linter:workflows",
            ],
        )

        ruff_result = subprocess.run(
            [sys.executable, "-B", str(meta), "ruff-inputs", str(repo)],
            stdout=subprocess.PIPE,
            check=True,
        )
        entries = [item.decode("utf-8") for item in ruff_result.stdout.split(b"\0") if item]
        self.assertEqual(entries[0], str(repo))
        rel_extensionless = {str(Path(entry).relative_to(repo).as_posix()) for entry in entries[1:]}
        self.assertEqual(rel_extensionless, set(POLICY["EXTENSIONLESS_PYTHON_SCRIPTS"]))

    def test_embedded_documentation_and_similar_prefixes_are_not_docs_only(self):
        for path in (
            "cli/src/README.md",
            "cli/src/docs/guide.md",
            "docs-build/input",
            ".agents-build/input",
            "cli/tests-extra/input",
        ):
            with self.subTest(path=path):
                outputs = classify([path])
                self.assertFalse(outputs["docs_only"])
                self.assertTrue(outputs["run_release"])
                self.assertTrue(outputs["run_build_linux"])
                self.assertTrue(outputs["run_build_windows"])
