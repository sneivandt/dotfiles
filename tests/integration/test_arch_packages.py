#!/usr/bin/env python3
"""Offline contract, namcap, and synthetic-archive packaging tests for packages/*/."""

import argparse
from collections import defaultdict
from collections.abc import Callable
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile

_SYNTHETIC_PKGVER = "1.0.0"
_DUMMY_SHA256 = "0" * 64

# Benign namcap warnings inherent to our dotfiles PKGBUILD conventions:
# - Tracked recipes document ownership in a comment rather than a Maintainer header.
# - Arch-specific source arrays (`source_x86_64`) and upstream arch translation
#   (`local upstream_arch=x86_64`) trigger namcap's literal `x86_64` regex.
_ALLOWED_NAMCAP_WARNINGS = (
    re.compile(r"^PKGBUILD \([^)]+\) W: Missing Maintainer tag$"),
    re.compile(r"^PKGBUILD \([^)]+\) W: Reference to x86_64 should be changed to \$CARCH$"),
)


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sha256_file(path: Path) -> str:
    return _sha256_bytes(path.read_bytes())


def _write_version_sh(
    directory: Path,
    *,
    pkgver: str = _SYNTHETIC_PKGVER,
    sha256_x86_64: str = _DUMMY_SHA256,
    sha256_aarch64: str = _DUMMY_SHA256,
) -> None:
    (directory / "version.sh").write_text(
        f"pkgver='{pkgver}'\n"
        f"sha256sums_x86_64=('{sha256_x86_64}')\n"
        f"sha256sums_aarch64=('{sha256_aarch64}')\n",
        encoding="utf-8",
    )


def _parse_srcinfo(text: str) -> dict[str, list[str]]:
    fields: dict[str, list[str]] = defaultdict(list)
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or " = " not in line:
            continue
        key, value = line.split(" = ", 1)
        fields[key.strip()].append(value.strip())
    return fields


def _run(
    command: list[str],
    *,
    cwd: Path,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


def _require_ok(
    result: subprocess.CompletedProcess[str], context: str
) -> subprocess.CompletedProcess[str]:
    if result.returncode != 0:
        raise AssertionError(
            f"{context} failed (exit {result.returncode}):\n"
            f"stdout:\n{result.stdout}\n"
            f"stderr:\n{result.stderr}"
        )
    return result


def _host_arch() -> str:
    machine = platform.machine()
    if machine in ("x86_64", "amd64"):
        return "x86_64"
    if machine in ("aarch64", "arm64"):
        return "aarch64"
    raise AssertionError(f"Unsupported architecture for makepkg test: {machine}")


def _make_tar_gz(entries: dict[str, tuple[bytes, int]]) -> bytes:
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for name, (content, mode) in entries.items():
            info = tarfile.TarInfo(name=name)
            info.size = len(content)
            info.mode = mode
            archive.addfile(info, io.BytesIO(content))
    return buffer.getvalue()


def _make_ar(members: list[tuple[str, bytes]]) -> bytes:
    """Build a standard GNU/Debian `ar` archive without requiring binutils `ar`."""
    chunks = [b"!<arch>\n"]
    for name, content in members:
        encoded_name = name.encode("ascii")
        if len(encoded_name) > 16:
            raise ValueError(f"ar member name too long: {name}")
        header = (
            encoded_name.ljust(16, b" ")
            + b"0".ljust(12, b" ")
            + b"0".ljust(6, b" ")
            + b"0".ljust(6, b" ")
            + b"100644".ljust(8, b" ")
            + str(len(content)).encode("ascii").ljust(10, b" ")
            + b"`\n"
        )
        assert len(header) == 60
        chunks.append(header)
        chunks.append(content)
        if len(content) % 2 == 1:
            chunks.append(b"\n")
    return b"".join(chunks)


def _check_contract(pkg_dir: Path, work_dir: Path) -> dict[str, list[str]]:
    recipe_name = pkg_dir.name
    release_path = pkg_dir / "release.json"
    if not release_path.is_file():
        raise AssertionError(f"{recipe_name}: missing release.json")
    release = json.loads(release_path.read_text(encoding="utf-8"))

    _write_version_sh(work_dir)
    srcinfo_res = _require_ok(
        _run(["makepkg", "--printsrcinfo"], cwd=work_dir),
        f"{recipe_name}: makepkg --printsrcinfo",
    )
    srcinfo = _parse_srcinfo(srcinfo_res.stdout)

    package_base = release["package_base"]
    repository = release["repository"]
    tag_prefix = release.get("tag_prefix", "v")
    assets = release["assets"]

    if srcinfo.get("pkgbase") != [package_base]:
        raise AssertionError(
            f"{recipe_name}: pkgbase {srcinfo.get('pkgbase')} != [{package_base!r}]"
        )
    if srcinfo.get("pkgname") != [package_base]:
        raise AssertionError(
            f"{recipe_name}: pkgname {srcinfo.get('pkgname')} != [{package_base!r}]"
        )
    if srcinfo.get("pkgver") != [_SYNTHETIC_PKGVER]:
        raise AssertionError(f"{recipe_name}: unexpected pkgver {srcinfo.get('pkgver')}")
    if sorted(srcinfo.get("arch", [])) != ["aarch64", "x86_64"]:
        raise AssertionError(f"{recipe_name}: unexpected arch {srcinfo.get('arch')}")
    if not srcinfo.get("provides"):
        raise AssertionError(f"{recipe_name}: missing provides")

    expected_url = f"https://github.com/{repository}"
    if srcinfo.get("url") != [expected_url]:
        raise AssertionError(f"{recipe_name}: url {srcinfo.get('url')} != [{expected_url!r}]")

    for install_script in srcinfo.get("install", []):
        if not (pkg_dir / install_script).is_file():
            raise AssertionError(
                f"{recipe_name}: declared install script missing: {install_script}"
            )

    local_sources = [src for src in srcinfo.get("source", []) if "://" not in src]
    local_sums = srcinfo.get("sha256sums", [])
    if len(local_sources) != len(local_sums):
        raise AssertionError(
            f"{recipe_name}: local sources ({len(local_sources)}) != sha256sums ({len(local_sums)})"
        )
    for src, expected_sum in zip(local_sources, local_sums, strict=True):
        src_path = pkg_dir / src
        if not src_path.is_file():
            raise AssertionError(f"{recipe_name}: missing local source {src}")
        actual_sum = _sha256_file(src_path)
        if actual_sum != expected_sum:
            raise AssertionError(
                f"{recipe_name}: local source {src} sha256 {actual_sum} != declared {expected_sum}"
            )

    for arch in ("x86_64", "aarch64"):
        if arch not in assets:
            raise AssertionError(f"{recipe_name}: release.json missing asset for {arch}")
        arch_sources = srcinfo.get(f"source_{arch}", [])
        if len(arch_sources) != 1:
            raise AssertionError(f"{recipe_name}: expected 1 source_{arch}, got {arch_sources}")
        source_entry = arch_sources[0]
        if "::" not in source_entry:
            raise AssertionError(
                f"{recipe_name}: source_{arch} must rename download with local::url: {source_entry}"
            )
        _, source_url = source_entry.split("::", 1)
        rendered_asset = assets[arch].replace("{version}", _SYNTHETIC_PKGVER)
        expected_source_url = (
            f"https://github.com/{repository}/releases/download/"
            f"{tag_prefix}{_SYNTHETIC_PKGVER}/{rendered_asset}"
        )
        if source_url != expected_source_url:
            raise AssertionError(
                f"{recipe_name}: source_{arch} URL {source_url!r} "
                f"!= release.json {expected_source_url!r}"
            )

    return srcinfo


def _check_namcap(pkg_dir: Path, work_dir: Path) -> None:
    recipe_name = pkg_dir.name
    _write_version_sh(work_dir)
    # namcap parses PKGBUILDs under restricted bash (`bash -r`), which forbids
    # paths containing `/` in `source ./version.sh`. Inline the generated
    # version.sh contents into a disposable PKGBUILD copy for namcap only.
    pkgbuild_text = (work_dir / "PKGBUILD").read_text(encoding="utf-8")
    version_text = (work_dir / "version.sh").read_text(encoding="utf-8")
    source_line = "source ./version.sh"
    if pkgbuild_text.count(source_line) != 1:
        raise AssertionError(f"{recipe_name}: expected one '{source_line}' line in PKGBUILD")
    namcap_dir = work_dir.parent / f"{work_dir.name}-namcap"
    shutil.copytree(work_dir, namcap_dir)
    (namcap_dir / "PKGBUILD").write_text(
        pkgbuild_text.replace(source_line, version_text.rstrip("\n"), 1),
        encoding="utf-8",
    )
    result = _run(["namcap", "PKGBUILD"], cwd=namcap_dir)
    if result.returncode != 0:
        raise AssertionError(
            f"{recipe_name}: namcap exited {result.returncode}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    unexpected: list[str] = []
    for raw_line in result.stdout.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if any(pattern.match(line) for pattern in _ALLOWED_NAMCAP_WARNINGS):
            continue
        unexpected.append(line)
    if unexpected:
        details = "\n".join(unexpected)
        raise AssertionError(f"{recipe_name}: unexpected namcap diagnostics:\n{details}")


def _local_source_filename(srcinfo: dict[str, list[str]], arch: str) -> str:
    entry = srcinfo[f"source_{arch}"][0]
    local_name, _ = entry.split("::", 1)
    return local_name


def _run_makepkg(
    pkg_dir: Path,
    local_filename: str,
    archive_bytes: bytes,
    arch: str,
    scratch: Path,
) -> tuple[subprocess.CompletedProcess[str], Path]:
    if scratch.exists():
        shutil.rmtree(scratch)
    shutil.copytree(pkg_dir, scratch)
    archive_path = scratch / local_filename
    archive_path.write_bytes(archive_bytes)
    digest = _sha256_bytes(archive_bytes)
    _write_version_sh(
        scratch,
        sha256_x86_64=digest if arch == "x86_64" else _DUMMY_SHA256,
        sha256_aarch64=digest if arch == "aarch64" else _DUMMY_SHA256,
    )
    env = os.environ.copy()
    env["PKGEXT"] = ".pkg.tar"
    result = _run(["makepkg", "--nodeps", "--cleanbuild", "--force"], cwd=scratch, env=env)
    return result, scratch


def _assert_symlink_target(path: Path, expected: str) -> None:
    if not path.is_symlink():
        raise AssertionError(f"Expected symlink at {path}")
    actual = os.readlink(path)
    if actual != expected:
        raise AssertionError(f"Symlink {path} -> {actual!r}, expected {expected!r}")


def _assert_executable(path: Path) -> None:
    if not path.is_file():
        raise AssertionError(f"Expected file at {path}")
    mode = stat.S_IMODE(path.stat().st_mode)
    if (mode & 0o111) == 0:
        raise AssertionError(f"Expected executable file at {path}, mode was {oct(mode)}")


def _test_apm_packaging(
    pkg_dir: Path, srcinfo: dict[str, list[str]], arch: str, base: Path
) -> None:
    upstream_arch = "arm64" if arch == "aarch64" else "x86_64"
    bundle = f"apm-linux-{upstream_arch}"
    local_filename = _local_source_filename(srcinfo, arch)

    valid_archive = _make_tar_gz(
        {
            f"{bundle}/apm": (b"#!/bin/sh\necho apm\n", 0o755),
            f"{bundle}/_internal/apm_cli-1.0.0.dist-info/licenses/LICENSE": (
                b"MIT license fixture\n",
                0o644,
            ),
        }
    )
    res, work = _run_makepkg(pkg_dir, local_filename, valid_archive, arch, base / "valid")
    _require_ok(res, "apm: valid makepkg")
    pkgroot = work / "pkg" / "apm-dotfiles"
    _assert_executable(pkgroot / "opt/apm/apm")
    _assert_symlink_target(pkgroot / "usr/bin/apm", "/opt/apm/apm")
    license_out = pkgroot / "usr/share/licenses/apm-dotfiles/LICENSE"
    if license_out.read_text(encoding="utf-8") != "MIT license fixture\n":
        raise AssertionError(f"apm: unexpected LICENSE content in {license_out}")

    missing_license = _make_tar_gz({f"{bundle}/apm": (b"#!/bin/sh\necho apm\n", 0o755)})
    res, _ = _run_makepkg(pkg_dir, local_filename, missing_license, arch, base / "missing-license")
    if res.returncode == 0 or "Expected exactly one APM license file" not in res.stderr:
        raise AssertionError(
            f"apm: expected missing-LICENSE failure, got exit {res.returncode}\n"
            f"stderr:\n{res.stderr}"
        )

    duplicate_license = _make_tar_gz(
        {
            f"{bundle}/apm": (b"#!/bin/sh\necho apm\n", 0o755),
            f"{bundle}/_internal/apm_cli-1.0.0.dist-info/licenses/LICENSE": (b"A\n", 0o644),
            f"{bundle}/_internal/apm_cli-2.0.0.dist-info/licenses/LICENSE": (b"B\n", 0o644),
        }
    )
    res, _ = _run_makepkg(
        pkg_dir, local_filename, duplicate_license, arch, base / "duplicate-license"
    )
    if res.returncode == 0 or "Expected exactly one APM license file" not in res.stderr:
        raise AssertionError(
            f"apm: expected duplicate-LICENSE failure, got exit {res.returncode}\n"
            f"stderr:\n{res.stderr}"
        )


def _test_copilot_app_packaging(
    pkg_dir: Path, srcinfo: dict[str, list[str]], arch: str, base: Path
) -> None:
    local_filename = _local_source_filename(srcinfo, arch)
    control_tar = _make_tar_gz({"./control": (b"Package: github-copilot\n", 0o644)})
    data_tar = _make_tar_gz(
        {
            "./usr/bin/github-copilot": (b"#!/bin/sh\necho copilot-app\n", 0o755),
            "./usr/share/applications/github-copilot.desktop": (
                b"[Desktop Entry]\nName=GitHub Copilot\n",
                0o644,
            ),
        }
    )
    valid_deb = _make_ar(
        [
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", control_tar),
            ("data.tar.gz", data_tar),
        ]
    )
    res, work = _run_makepkg(pkg_dir, local_filename, valid_deb, arch, base / "valid")
    _require_ok(res, "github-copilot-app: valid makepkg")
    pkgroot = work / "pkg" / "github-copilot-app-dotfiles"
    _assert_executable(pkgroot / "usr/bin/github-copilot")
    desktop_file = pkgroot / "usr/share/applications/github-copilot.desktop"
    if "Name=GitHub Copilot" not in desktop_file.read_text(encoding="utf-8"):
        raise AssertionError(f"github-copilot-app: unexpected desktop file {desktop_file}")

    broken_deb = _make_ar([("debian-binary", b"2.0\n"), ("control.tar.gz", control_tar)])
    res, _ = _run_makepkg(pkg_dir, local_filename, broken_deb, arch, base / "missing-data")
    if res.returncode == 0 or "does not contain a data.tar.* member" not in res.stderr:
        raise AssertionError(
            f"github-copilot-app: expected missing data.tar failure, got exit {res.returncode}\n"
            f"stderr:\n{res.stderr}"
        )


def _test_copilot_cli_packaging(
    pkg_dir: Path, srcinfo: dict[str, list[str]], arch: str, base: Path
) -> None:
    local_filename = _local_source_filename(srcinfo, arch)
    stub = b'#!/bin/sh\nif [ "$1" = completion ]; then printf "# copilot %s\\n" "$2"; fi\n'
    archive = _make_tar_gz({"copilot": (stub, 0o755)})
    res, work = _run_makepkg(pkg_dir, local_filename, archive, arch, base / "valid")
    _require_ok(res, "github-copilot-cli: valid makepkg")
    pkgroot = work / "pkg" / "github-copilot-cli-dotfiles"
    _assert_executable(pkgroot / "usr/bin/copilot")
    expected_completions = {
        "usr/share/bash-completion/completions/copilot": "# copilot bash\n",
        "usr/share/zsh/site-functions/_copilot": "# copilot zsh\n",
        "usr/share/fish/vendor_completions.d/copilot.fish": "# copilot fish\n",
    }
    for rel, content in expected_completions.items():
        actual = (pkgroot / rel).read_text(encoding="utf-8")
        if actual != content:
            raise AssertionError(f"github-copilot-cli: {rel} was {actual!r}, expected {content!r}")
    if (pkgroot / "usr/share/licenses/github-copilot-cli-dotfiles/LICENSE").read_bytes() != (
        pkg_dir / "LICENSE"
    ).read_bytes():
        raise AssertionError("github-copilot-cli: packaged LICENSE does not match tracked LICENSE")


def _test_openai_codex_packaging(
    pkg_dir: Path, srcinfo: dict[str, list[str]], arch: str, base: Path
) -> None:
    local_filename = _local_source_filename(srcinfo, arch)
    codex_stub = b'#!/bin/sh\nif [ "$1" = completion ]; then printf "# codex %s\\n" "$2"; fi\n'
    archive = _make_tar_gz(
        {
            "bin/codex": (codex_stub, 0o755),
            "bin/codex-code-mode-host": (b"#!/bin/sh\nexit 0\n", 0o755),
            "codex-package.json": (b'{"name":"codex"}\n', 0o644),
            "codex-path": (b"codex\n", 0o644),
            "codex-resources/placeholder.txt": (b"resource\n", 0o644),
        }
    )
    res, work = _run_makepkg(pkg_dir, local_filename, archive, arch, base / "valid")
    _require_ok(res, "openai-codex: valid makepkg")
    pkgroot = work / "pkg" / "openai-codex-dotfiles"
    _assert_executable(pkgroot / "opt/openai-codex/bin/codex")
    _assert_executable(pkgroot / "opt/openai-codex/bin/codex-code-mode-host")
    _assert_symlink_target(pkgroot / "usr/bin/codex", "/opt/openai-codex/bin/codex")
    _assert_symlink_target(
        pkgroot / "usr/bin/codex-code-mode-host",
        "/opt/openai-codex/bin/codex-code-mode-host",
    )
    expected_completions = {
        "usr/share/bash-completion/completions/codex": "# codex bash\n",
        "usr/share/zsh/site-functions/_codex": "# codex zsh\n",
        "usr/share/fish/vendor_completions.d/codex.fish": "# codex fish\n",
        "usr/share/elvish/lib/codex.elv": "# codex elvish\n",
        "usr/share/powershell/Completions/codex.ps1": "# codex powershell\n",
    }
    for rel, content in expected_completions.items():
        actual = (pkgroot / rel).read_text(encoding="utf-8")
        if actual != content:
            raise AssertionError(f"openai-codex: {rel} was {actual!r}, expected {content!r}")
    for doc in ("LICENSE", "NOTICE"):
        if (pkgroot / "usr/share/licenses/openai-codex-dotfiles" / doc).read_bytes() != (
            pkg_dir / doc
        ).read_bytes():
            raise AssertionError(f"openai-codex: packaged {doc} does not match tracked {doc}")


def _test_powershell_packaging(
    pkg_dir: Path, srcinfo: dict[str, list[str]], arch: str, base: Path
) -> None:
    local_filename = _local_source_filename(srcinfo, arch)
    # Intentionally store pwsh as 0644 in the archive so package()'s chmod 755 is exercised.
    archive = _make_tar_gz(
        {
            "pwsh": (b"#!/bin/sh\necho pwsh\n", 0o644),
            "LICENSE.txt": (b"PowerShell MIT fixture\n", 0o644),
        }
    )
    res, work = _run_makepkg(pkg_dir, local_filename, archive, arch, base / "valid")
    _require_ok(res, "powershell: valid makepkg")
    pkgroot = work / "pkg" / "powershell-dotfiles"
    major = _SYNTHETIC_PKGVER.split(".", 1)[0]
    expected_pwsh = pkgroot / f"opt/microsoft/powershell/{major}/pwsh"
    _assert_executable(expected_pwsh)
    _assert_symlink_target(pkgroot / "usr/bin/pwsh", f"/opt/microsoft/powershell/{major}/pwsh")
    license_out = pkgroot / "usr/share/licenses/powershell-dotfiles/LICENSE"
    if license_out.read_text(encoding="utf-8") != "PowerShell MIT fixture\n":
        raise AssertionError(f"powershell: unexpected LICENSE content in {license_out}")


_PACKAGING_TESTS: dict[str, Callable[[Path, dict[str, list[str]], str, Path], None]] = {
    "apm": _test_apm_packaging,
    "github-copilot-app": _test_copilot_app_packaging,
    "github-copilot-cli": _test_copilot_cli_packaging,
    "openai-codex": _test_openai_codex_packaging,
    "powershell": _test_powershell_packaging,
}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Verify Arch package recipe contracts, namcap, and offline synthetic packaging."
    )
    parser.add_argument(
        "packages_dir",
        nargs="?",
        default=str(Path(__file__).resolve().parents[2] / "packages"),
        help="Path to the tracked packages/ directory.",
    )
    parser.add_argument(
        "--skip-namcap",
        action="store_true",
        help="Skip namcap checks (for local Arch runs where namcap is not installed).",
    )
    args = parser.parse_args(argv)

    packages_dir = Path(args.packages_dir).resolve()
    recipe_dirs = sorted(
        entry
        for entry in packages_dir.iterdir()
        if entry.is_dir() and (entry / "PKGBUILD").is_file()
    )
    if not recipe_dirs:
        raise AssertionError(f"No PKGBUILD recipes found under {packages_dir}")

    discovered_names = {entry.name for entry in recipe_dirs}
    expected_names = set(_PACKAGING_TESTS)
    if discovered_names != expected_names:
        raise AssertionError(
            f"Packaging test coverage drift: discovered {sorted(discovered_names)}, "
            f"expected {sorted(expected_names)}"
        )

    arch = _host_arch()
    with tempfile.TemporaryDirectory(prefix="dotfiles-arch-pkg-test-") as temp_str:
        temp_root = Path(temp_str)
        for pkg_dir in recipe_dirs:
            name = pkg_dir.name
            contract_copy = temp_root / f"{name}-contract"
            shutil.copytree(pkg_dir, contract_copy)
            srcinfo = _check_contract(pkg_dir, contract_copy)
            if not args.skip_namcap:
                _check_namcap(pkg_dir, contract_copy)
            _PACKAGING_TESTS[name](pkg_dir, srcinfo, arch, temp_root / f"{name}-pkg")
            namcap_label = "namcap skipped" if args.skip_namcap else "namcap"
            print(f"PASS {name} (contract, {namcap_label}, synthetic packaging)")

    print(f"Verified {len(recipe_dirs)} Arch package recipes.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
