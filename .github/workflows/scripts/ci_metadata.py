"""Shared CI workflow metadata consumed by classification, contract, and pre-push scripts."""

from collections.abc import Iterator
import importlib.util
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys

SCRIPTS = ".github/workflows/scripts/"
LINUX = SCRIPTS + "linux/"
WINDOWS = SCRIPTS + "windows/"

CARGO_PROFILE = "ci"
CONFIG_DRIFT_ARGS = (
    "cargo",
    "test",
    "--locked",
    "--profile",
    CARGO_PROFILE,
    "--test",
    "config_drift",
)
DOCS_NPM_CI_ARGS = ("ci", "--no-audit", "--no-fund")

LINUX_DEFAULT_STAGES = (
    "fmt",
    "clippy",
    "test",
    "rustdoc",
    "config",
    "docs",
    "ci",
    "shell",
    "zsh",
    "powershell",
    "python",
    "lua",
    "qmllint",
    "structured",
    "audit",
    "deny",
    "hooks",
    "hook-inputs",
    "wrapper",
    "prompt",
    "shell-config",
    "vim-config",
    "desktop-hypr",
    "desktop-python",
)
LINUX_OPTIONAL_STAGES = ("msrv", "qml")
LINUX_TEST_STAGES = (
    "test",
    "ci",
    "hooks",
    "hook-inputs",
    "wrapper",
    "prompt",
    "shell-config",
    "vim-config",
    "desktop-hypr",
    "desktop-python",
    "qml",
)
LINUX_LINT_STAGES = (
    "fmt",
    "clippy",
    "rustdoc",
    "config",
    "shell",
    "zsh",
    "powershell",
    "python",
    "lua",
    "qmllint",
    "structured",
    "audit",
    "deny",
)

WINDOWS_DEFAULT_STAGES = (
    "fmt",
    "clippy",
    "test",
    "rustdoc",
    "config",
    "docs",
    "ci",
    "powershell",
    "python",
    "structured",
    "audit",
    "deny",
    "wrapper",
    "prompt",
)
WINDOWS_OPTIONAL_STAGES = ("shell", "msrv")
WINDOWS_TEST_STAGES = ("test", "ci", "wrapper", "prompt")
WINDOWS_LINT_STAGES = (
    "fmt",
    "clippy",
    "rustdoc",
    "config",
    "powershell",
    "python",
    "structured",
    "audit",
    "deny",
)

PRE_PUSH_FLAG_STAGES = (
    ("rust_fmt", "fmt"),
    ("rust_checks", "clippy"),
    ("rust_checks", "test"),
    ("rust_checks", "rustdoc"),
    ("rust_checks", "msrv"),
    ("validate_config", "config"),
    ("audit", "audit"),
    ("deny", "deny"),
    ("desktop_qml", "qml"),
)

PRE_PUSH_DEFERRED_FLAGS = (
    "run_build_windows",
    "run_profile_linux",
    "run_profile_windows",
    "run_roundtrip_linux",
    "run_roundtrip_windows",
    "run_app_tests",
    "run_app_windows",
    "run_wrapper_linux",
    "run_wrapper_windows",
    "run_release",
    "run_apm",
    "run_apm_windows",
)

INFORMATIONAL_JOBS = frozenset({"coverage"})

JOB_CONDITIONS = {
    "rust-fmt": "run_rust_fmt",
    "lint": "run_lint",
    "powershell-prompt": "run_prompt",
    "desktop-script-regressions": "run_desktop_scripts",
    "docs": "run_docs_site",
    "docs-links": "run_docs_checks",
    "docs-contracts": "run_docs_contracts",
    "desktop-qml": "run_desktop_qml",
    "validate-config": "run_validate_config",
    "audit": "run_audit",
    "deny": "run_deny",
    "build-linux": "run_build_linux",
    "msrv": "run_rust_checks",
    "coverage": "run_rust_checks",
    "clippy-windows": "run_rust_checks",
    "build-windows": "run_build_windows",
    "integration-linux": "run_profile_linux",
    "integration-windows": "run_profile_windows",
    "test-install-uninstall": "run_roundtrip_linux",
    "test-install-uninstall-windows": "run_roundtrip_windows",
    "test-apm-windows": "run_apm_windows",
    "test-applications": "run_app_tests",
    "test-applications-windows": "run_app_windows",
    "test-git-hooks": "run_git_hooks",
    "test-shell-wrapper-linux": "run_wrapper_linux",
    "test-shell-wrapper-windows": "run_wrapper_windows",
    "test-hook-inputs": "run_hook_inputs",
}

SPECIAL_CONDITIONS = {
    "validate-config": "needs.classify-changes.outputs.run_validate_config == 'true' && needs.build-linux.result == 'success'",
}

# Classification flags not mapped 1:1 to a top-level job condition in ci.yml.
AUXILIARY_FLAGS = (
    "run_config_drift",
    "run_apm",
    "run_lock",
    "run_desktop_python",
    "run_release",
)

FLAGS = tuple(dict.fromkeys((*JOB_CONDITIONS.values(), *AUXILIARY_FLAGS)))

ARTIFACT_DEPENDENCIES = {
    "validate-config": "linux",
    "integration-linux": "linux",
    "integration-windows": "windows",
    "test-install-uninstall": "linux",
    "test-install-uninstall-windows": "windows",
    "test-apm-windows": "windows",
    "test-applications": "linux",
    "test-applications-windows": "windows",
    "test-shell-wrapper-linux": "linux",
    "test-shell-wrapper-windows": "windows",
}

MATRIX_JOBS = {
    "lint": "lint_matrix",
    "test-applications": "app_matrix",
}

APPS = {
    "git": {
        "application": "git",
        "script": "tests/integration/test_git.py",
        "config_script": "",
        "config_args": "",
        "packages": "git",
        "tests": "config aliases behavior clean hooks delta",
    },
    "bash": {
        "application": "bash",
        "script": "tests/integration/test_bash.py",
        "config_script": "",
        "config_args": "",
        "packages": "bash git",
        "tests": "startup prompt",
    },
    "zsh": {
        "application": "zsh",
        "script": "tests/integration/test_zsh.py",
        "config_script": "tests/shell/test_shell_config.py",
        "config_args": "",
        "packages": "zsh fzf wget libarchive-tools bat zstd tmux openssh-client desktop-file-utils",
        "tests": "completion history",
    },
    "vim": {
        "application": "vim",
        "script": "tests/integration/test_vim.py",
        "config_script": "tests/vim/test_vim_config.py",
        "config_args": "--editor vim",
        "packages": "vim",
        "tests": "opens",
    },
    "nvim": {
        "application": "nvim",
        "script": "tests/integration/test_nvim.py",
        "config_script": "tests/vim/test_vim_config.py",
        "config_args": "--editor nvim",
        "packages": "neovim",
        "tests": "opens plugins",
    },
}

LINTERS = {
    "shell": {
        "name": "ShellCheck",
        "setup": f"sh {LINUX}install-apt-packages.sh shellcheck",
        "check": "shell",
    },
    "zsh": {
        "name": "Zsh syntax",
        "setup": f"sh {LINUX}install-apt-packages.sh zsh",
        "check": "zsh",
    },
    "powershell": {
        "name": "PSScriptAnalyzer",
        # Version pin is intentionally maintained inline; see design-decisions.md.
        "setup": 'pwsh -NoProfile -Command "Install-Module -Name PSScriptAnalyzer -RequiredVersion 1.25.0 -Force -Scope CurrentUser"',
        "check": "powershell",
    },
    "python": {
        "name": "Python (Ruff)",
        "setup": f"sh {LINUX}install-ruff.sh",
        "check": "python",
    },
    "lua": {
        "name": "Lua (Luacheck)",
        "setup": f"sh {LINUX}install-luacheck.sh",
        "check": "lua",
    },
    "structured": {
        "name": "Structured files (JSON/TOML/YAML/XML)",
        "setup": ":",
        "check": "structured",
    },
}

LINTER_STAGES = {spec["name"]: stage for stage, spec in LINTERS.items()}

EXTENSIONLESS_PYTHON_SCRIPTS = frozenset(
    {
        "symlinks/local/bin/code-insiders",
    }
)

SHELL_SCRIPT_EXACT = frozenset(
    {
        "hooks/pre-commit",
        "symlinks/bashrc",
        "symlinks/bash_profile",
        "symlinks/config/pacman/makepkg.conf",
    }
)

SHELL_SCRIPT_PREFIXES = (
    "symlinks/config/git/templates/hooks/",
    "symlinks/config/git/templates/hooks.local/",
)

SHELL_SCRIPT_EXTENSIONS = (".sh", ".bash")
ZSH_SCRIPT_EXACT = frozenset(
    {
        "symlinks/zshrc",
        "symlinks/zprofile",
    }
)
ZSH_SCRIPT_PREFIXES = ("symlinks/config/zsh/functions/",)
ZSH_SCRIPT_EXTENSIONS = (".zsh",)
POWERSHELL_EXTENSIONS = (".ps1", ".psm1", ".psd1")
LUA_EXTENSIONS = (".lua",)
STRUCTURED_EXTENSIONS = (".json", ".toml", ".yml", ".yaml", ".xml")
STRUCTURED_EXACT = frozenset(
    {
        "symlinks/config/fontconfig/fonts.conf",
        "symlinks/config/nuget/nuget.config",
    }
)

LINTER_CONFIG_FILES = {
    "shell": frozenset({SCRIPTS + "shellcheck.sh"}),
    "powershell": frozenset({SCRIPTS + "psscriptanalyzer.ps1"}),
    "python": frozenset({".github/linters/ruff.toml", LINUX + "install-ruff.sh"}),
    "lua": frozenset({".github/linters/luacheckrc", LINUX + "install-luacheck.sh"}),
    "structured": frozenset({SCRIPTS + "check-structured-files.py", SCRIPTS + "workflow_yaml.py"}),
}

_PYTHON_SHEBANG_RE = re.compile(r"^python([0-9]+(\.[0-9]+)*)?$")
_SHELL_INTERPRETERS = frozenset({"sh", "bash", "dash", "ksh"})
_SHEBANG_SCAN_DIRS = ("symlinks", "hooks", "tests", ".github")


def python_script(path: str) -> bool:
    return path.endswith(".py") or path in EXTENSIONLESS_PYTHON_SCRIPTS


def shell_script(path: str) -> bool:
    parts = path.split("/")
    return (
        path.endswith(SHELL_SCRIPT_EXTENSIONS)
        or path in SHELL_SCRIPT_EXACT
        or path.startswith(SHELL_SCRIPT_PREFIXES)
        or (
            len(parts) == 3
            and parts[0] == "packages"
            and (parts[2] == "PKGBUILD" or parts[2].endswith(".install"))
        )
    )


def powershell_script(path: str) -> bool:
    return path.endswith(POWERSHELL_EXTENSIONS)


def zsh_script(path: str) -> bool:
    return (
        path.endswith(ZSH_SCRIPT_EXTENSIONS)
        or path in ZSH_SCRIPT_EXACT
        or path.startswith(ZSH_SCRIPT_PREFIXES)
    )


def lua_script(path: str) -> bool:
    return path.endswith(LUA_EXTENSIONS)


def structured_file(path: str) -> bool:
    return path.endswith(STRUCTURED_EXTENSIONS) or path in STRUCTURED_EXACT


def qml_file(path: str) -> bool:
    if path.startswith("symlinks/config/quickshell/"):
        return path.endswith((".qml", ".js"))
    return path.startswith("tests/desktop/quickshell/qml/tst_") and path.endswith(".qml")


def workflow_file(path: str) -> bool:
    parts = path.split("/")
    return (
        len(parts) == 3
        and parts[0] == ".github"
        and parts[1] == "workflows"
        and parts[2].endswith((".yml", ".yaml"))
    )


LINTER_MATCHERS = {
    "shell": shell_script,
    "zsh": zsh_script,
    "powershell": powershell_script,
    "python": python_script,
    "lua": lua_script,
    "qml": qml_file,
    "structured": structured_file,
    "workflows": workflow_file,
}

WRAPPER_PARITY_PATHS = frozenset(
    {
        "tests/wrapper/parity-contract.json",
        "tests/wrapper/test_parity.py",
    }
)

WRAPPER_LINUX_EXACT = frozenset(
    {
        "dotfiles.sh",
        "tests/wrapper/test_shell_wrapper_linux.py",
    }
)

WRAPPER_WINDOWS_EXACT = frozenset(
    {
        "dotfiles.ps1",
        "tests/wrapper/Test-ShellWrapper.ps1",
    }
)

CI_CONTRACT_GUARD_PATHS = frozenset(
    {
        ".github/workflows/ci.yml",
        ".github/workflows/pages.yml",
        ".github/workflows/mutation.yml",
        ".github/workflows/dependency-security.yml",
        SCRIPTS + "ci_metadata.py",
        SCRIPTS + "workflow_yaml.py",
        SCRIPTS + "classify-ci-changes.py",
        SCRIPTS + "check-ci-contract.py",
        SCRIPTS + "ci_contract_pages.py",
        SCRIPTS + "ci_contract_mutations.py",
    }
)


def config_guard_path(path: str) -> bool:
    return (path.startswith("conf/") and path.endswith(".toml")) or path.startswith(
        ("symlinks/", "system/", "packages/")
    )


def dependency_guard_path(path: str) -> bool:
    return path in {"cli/Cargo.toml", "cli/Cargo.lock", "cli/deny.toml"}


def wrapper_parity_guard_path(path: str) -> bool:
    return path in {"dotfiles.sh", "dotfiles.ps1"} or path.startswith("tests/wrapper/")


def wrapper_linux_guard_path(path: str) -> bool:
    return (
        path in WRAPPER_LINUX_EXACT
        or path in WRAPPER_PARITY_PATHS
        or path.startswith("tests/wrapper/linux/")
    )


def release_workflow_guard_path(path: str) -> bool:
    return path == ".github/workflows/release.yml"


def ci_contract_guard_path(path: str) -> bool:
    return path in CI_CONTRACT_GUARD_PATHS


def doc_links_guard_path(path: str) -> bool:
    return path.endswith(".md") or path == SCRIPTS + "check-doc-links.py"


def skills_guard_path(path: str) -> bool:
    return path.startswith(".agents/skills/") or path == "AGENTS.md"


GUARD_MATCHERS = {
    "config": config_guard_path,
    "dependency": dependency_guard_path,
    "wrapper-parity": wrapper_parity_guard_path,
    "wrapper-linux": wrapper_linux_guard_path,
    "release-workflow": release_workflow_guard_path,
    "ci-contract": ci_contract_guard_path,
    "doc-links": doc_links_guard_path,
    "skills": skills_guard_path,
}


def load_sibling(name: str, directory: Path | None = None):
    """Load a sibling Python module by stem without relying on sys.path."""
    if name in sys.modules:
        return sys.modules[name]
    base = Path(__file__).resolve().parent if directory is None else directory
    path = base / f"{name}.py"
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        raise ImportError(f"Cannot load sibling module {name} from {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def platform_check_stages(
    platform: str | None = None,
) -> tuple[tuple[str, ...], tuple[str, ...]]:
    """Return (default_stages, optional_stages) for the given platform."""
    target = sys.platform if platform is None else platform
    if target == "win32":
        return WINDOWS_DEFAULT_STAGES, WINDOWS_OPTIONAL_STAGES
    return LINUX_DEFAULT_STAGES, LINUX_OPTIONAL_STAGES


def platform_check_groups(platform: str | None = None) -> dict[str, tuple[str, ...]]:
    """Return group-flag stage mappings (--tests, --lint) for the given platform."""
    target = sys.platform if platform is None else platform
    if target == "win32":
        return {"--tests": WINDOWS_TEST_STAGES, "--lint": WINDOWS_LINT_STAGES}
    return {"--tests": LINUX_TEST_STAGES, "--lint": LINUX_LINT_STAGES}


def has_qt6_qmllint() -> bool:
    """Return whether a Qt 6 qmllint executable is available on this host."""
    qt_root = os.environ.get("QT_ROOT_DIR")
    if qt_root:
        candidate = Path(qt_root) / "bin" / "qmllint"
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return True
    qt6_path = Path("/usr/lib/qt6/bin/qmllint")
    if qt6_path.is_file() and os.access(qt6_path, os.X_OK):
        return True
    if shutil.which("qmllint6") is not None:
        return True
    resolved = shutil.which("qmllint")
    if resolved is None:
        return False
    try:
        probe = subprocess.run(
            [resolved, "--help"],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return False
    return "--ignore-settings" in (probe.stdout + probe.stderr)


def _shebang_interpreter(path: Path) -> str:
    with path.open("rb") as stream:
        first_line = stream.readline(256)
    if not first_line.startswith(b"#!"):
        return ""
    words = first_line[2:].decode("latin-1").split()
    if not words:
        return ""
    name = words[0].rsplit("/", 1)[-1]
    if name.removesuffix(".exe") == "env":
        name = next((word for word in words[1:] if not word.startswith("-")), "")
    return name.removesuffix(".exe")


def _script_files(root: Path) -> Iterator[Path]:
    # Unlike rglob, propagate directory read errors instead of omitting a subtree.
    pending = [path for path in root.iterdir() if path.name in _SHEBANG_SCAN_DIRS]
    while pending:
        for path in pending.pop().iterdir():
            mode = path.stat().st_mode
            if stat.S_ISDIR(mode):
                if not path.is_symlink():
                    pending.append(path)
                continue
            if not stat.S_ISREG(mode) or not os.access(path, os.R_OK):
                raise OSError(f"Cannot read linter input: {path}")
            yield path


def shell_inputs(root: Path) -> list[str]:
    """Include named shell fragments as well as scripts identified by shebang."""
    inputs = []
    wrapper = root / "dotfiles.sh"
    if os.path.lexists(wrapper):
        inputs.append(str(wrapper))
    for path in _script_files(root):
        if path.suffix == ".zsh":
            continue
        if shell_script(path.relative_to(root).as_posix()) or (
            _shebang_interpreter(path) in _SHELL_INTERPRETERS
        ):
            inputs.append(str(path))

    # Never descend into generated recipe pins, downloads, or build trees.
    for pattern in ("packages/*/PKGBUILD", "packages/*/*.install"):
        inputs.extend(str(path) for path in root.glob(pattern) if path.is_file())
    return sorted(inputs)


def ruff_inputs(root: Path) -> list[str]:
    """Return Ruff target paths: the repository root plus extensionless Python scripts."""
    scripts = (
        str(path)
        for path in _script_files(root)
        if not path.is_symlink()
        and path.suffix not in {".py", ".pyi"}
        and _PYTHON_SHEBANG_RE.fullmatch(_shebang_interpreter(path))
    )
    return [str(root), *sorted(scripts)]


def zsh_inputs(root: Path) -> list[str]:
    """Return repository-relative Zsh files checked with ``zsh -n``."""
    symlinks = root / "symlinks"
    if not symlinks.is_dir():
        return []
    inputs: list[str] = []
    for candidate in sorted(symlinks.rglob("*")):
        if candidate.is_symlink() or not candidate.is_file():
            continue
        rel = candidate.relative_to(root).as_posix()
        if zsh_script(rel):
            inputs.append(rel)
    return inputs


def snapshot_commit(
    root: Path,
    head: str,
    destination: Path,
    *,
    symlinks: bool | None = None,
    env: dict[str, str] | None = None,
) -> None:
    """Create a detached isolated checkout of a commit with hooks disabled."""
    subprocess.run(
        [
            "git",
            "clone",
            "--quiet",
            "--template=",
            "--shared",
            "--no-checkout",
            str(root),
            str(destination),
        ],
        cwd=root,
        env=env,
        check=True,
    )
    hooks = destination.parent / "empty-hooks"
    hooks.mkdir(exist_ok=True)
    options = ["-c", f"core.hooksPath={hooks}"]
    use_symlinks = (sys.platform != "win32") if symlinks is None else symlinks
    if not use_symlinks:
        options.extend(["-c", "core.symlinks=false"])
    subprocess.run(
        ["git", "-C", str(destination), *options, "checkout", "--quiet", "--detach", head],
        cwd=destination,
        env=env,
        check=True,
    )


def classify_staged(paths: list[str]) -> list[str]:
    """Return sorted guard:<name> and linter:<name> tokens matching any staged path."""
    matched_guards = sorted(
        name for name, matcher in GUARD_MATCHERS.items() if any(matcher(path) for path in paths)
    )
    matched_linters = sorted(
        name for name, matcher in LINTER_MATCHERS.items() if any(matcher(path) for path in paths)
    )
    return [
        *(f"guard:{name}" for name in matched_guards),
        *(f"linter:{name}" for name in matched_linters),
    ]


def _cli(argv: list[str]) -> int:
    if len(argv) == 1 and argv[0] == "classify-staged":
        raw = sys.stdin.buffer.read()
        paths = [
            entry.decode("utf-8", errors="surrogateescape") for entry in raw.split(b"\0") if entry
        ]
        for token in classify_staged(paths):
            print(token)
        return 0
    if len(argv) == 2 and argv[0] in {"filter-linter", "has-linter", "has-guard"}:
        matchers = GUARD_MATCHERS if argv[0] == "has-guard" else LINTER_MATCHERS
        matcher = matchers.get(argv[1])
        if matcher is None:
            kind = "guard" if argv[0] == "has-guard" else "linter"
            print(f"Unknown {kind} category: {argv[1]}", file=sys.stderr)
            return 2
        raw = sys.stdin.buffer.read()
        matched = [
            entry
            for entry in raw.split(b"\0")
            if entry and matcher(entry.decode("utf-8", errors="surrogateescape"))
        ]
        if argv[0] in {"has-linter", "has-guard"}:
            return 0 if matched else 1
        if matched:
            sys.stdout.buffer.write(b"\0".join(matched) + b"\0")
        return 0
    if len(argv) == 2 and argv[0] in {"ruff-inputs", "shell-inputs"}:
        discover = ruff_inputs if argv[0] == "ruff-inputs" else shell_inputs
        try:
            targets = discover(Path(argv[1]))
        except OSError as error:
            print(f"Cannot discover {argv[0]}: {error}", file=sys.stderr)
            return 1
        for target in targets:
            sys.stdout.buffer.write(os.fsencode(target) + b"\0")
        return 0
    print(
        "Usage: ci_metadata.py "
        "<classify-staged|filter-linter|has-linter|has-guard <category>|ruff-inputs <dir>|shell-inputs <dir>>",
        file=sys.stderr,
    )
    return 2


if __name__ == "__main__":
    sys.exit(_cli(sys.argv[1:]))
