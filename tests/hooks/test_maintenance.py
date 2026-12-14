#!/usr/bin/env python3
"""Exercise Git templates and cleanup commands without changing the host.

Usage: python3 -B tests/hooks/test_maintenance.py [--strict]
"""

import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = ROOT / "symlinks/config/git/templates"
sys.path.insert(0, str(ROOT / "tests"))

from runner import pop_strict_flag, run_test_cases


class GitTemplatesTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="dotfiles-git-maintenance-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.home = self.root / "home"
        self.templates = self.home / ".config/git/templates"
        shutil.copytree(TEMPLATES, self.templates)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(
            HOME=str(self.home),
            GIT_CONFIG_GLOBAL="/dev/null",
            GIT_CONFIG_NOSYSTEM="1",
            GIT_CONFIG_COUNT="0",
            GIT_AUTHOR_NAME="Test",
            GIT_AUTHOR_EMAIL="ci@test.local",
            GIT_COMMITTER_NAME="Test",
            GIT_COMMITTER_EMAIL="ci@test.local",
        )
        self.repo = self.root / "repo"
        self.git(
            "init",
            "-q",
            "-b",
            "main",
            "--template=" + str(self.templates),
            str(self.repo),
            cwd=self.root,
        )
        self.git("commit", "--allow-empty", "-qm", "base")

    def git(self, *args, cwd=None):
        result = subprocess.run(
            ["git", *args],
            cwd=cwd or self.repo,
            env=self.env,
            text=True,
            capture_output=True,
            check=True,
        )
        return result.stdout.strip()

    def push(self, branch, remote="upstream", url=None, prefix=""):
        payload = prefix + f"refs/heads/local {'1' * 40} refs/heads/{branch} {'0' * 40}\n"
        return subprocess.run(
            [
                str(self.repo / ".git/hooks/pre-push"),
                remote,
                url or str(self.root / "missing-remote"),
            ],
            cwd=self.repo,
            env=self.env,
            input=payload,
            text=True,
            capture_output=True,
        ).returncode

    def test_destination_default_and_configured_branches(self):
        self.git("remote", "add", "upstream", str(self.root / "missing-remote"))
        self.git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main")
        self.git("symbolic-ref", "refs/remotes/upstream/HEAD", "refs/remotes/upstream/trunk")
        self.git("config", "--add", "dotfiles.protectedBranch", "release/stable")
        self.git("config", "--add", "dotfiles.protectedBranch", "dev")
        for branch in ["main", "master", "develop", "trunk", "release/stable", "dev"]:
            with self.subTest(branch=branch):
                self.assertEqual(self.push(branch), 1)
        self.assertEqual(self.push("feature"), 0)
        self.assertEqual(self.push("release/stable-fix"), 0)
        prefix = f"refs/heads/feature {'1' * 40} refs/heads/feature {'0' * 40}\n"
        self.assertEqual(self.push("trunk", prefix=prefix), 1)

    def test_uncached_default_discovery_preserves_push_input(self):
        remote = self.root / "remote.git"
        self.git("init", "--bare", "-q", "-b", "trunk", str(remote))
        self.git("push", "-q", str(remote), "main:trunk")
        self.assertEqual(self.push("trunk", url=str(remote)), 1)
        self.assertEqual(self.push("feature", url=str(remote)), 0)

    def test_split_push_destination_ignores_fetch_default(self):
        destination = self.root / "destination.git"
        self.git("remote", "add", "upstream", str(self.root / "fetch.git"))
        self.git("remote", "set-url", "--push", "upstream", str(destination))
        self.git("symbolic-ref", "refs/remotes/upstream/HEAD", "refs/remotes/upstream/trunk")
        self.assertEqual(self.push("feature", url=str(destination)), 1)

        self.git("init", "--bare", "-q", "-b", "stable", str(destination))
        self.git(
            "--git-dir=" + str(destination), "fetch", "-q", str(self.repo), "main:refs/heads/stable"
        )
        self.assertEqual(self.push("stable", url=str(destination)), 1)
        self.assertEqual(self.push("trunk", url=str(destination)), 0)
        self.assertEqual(self.push("feature", url=str(destination)), 0)

    def test_owned_github_repository_is_exempt(self):
        self.git("config", "github.user", "test-owner")
        ssh_host = "git@" + "github.com"
        for url in [
            "https://github.com/test-owner/repo.git",
            f"{ssh_host}:test-owner/repo.git",
            f"ssh://{ssh_host}/test-owner/repo.git",
        ]:
            with self.subTest(url=url):
                self.assertEqual(self.push("main", remote="origin", url=url), 0)

    def test_merge_and_rebase_cleanup_preserve_work(self):
        remote = self.root / "remote"
        self.git("clone", "-q", "--template=", str(self.repo), str(remote))
        # The remote advances independently while the clone has local work.
        clone = self.root / "clone"
        self.git("clone", "-q", "--template=" + str(self.templates), str(remote), str(clone))
        self.git("branch", "old", cwd=clone)
        self.git("branch", "dev", cwd=clone)
        self.git("worktree", "add", "-q", "-b", "held", str(self.root / "held"), cwd=clone)
        self.git("switch", "-qc", "unmerged", cwd=clone)
        (clone / "unmerged").write_text("unmerged work")
        self.git("add", "unmerged", cwd=clone)
        self.git("commit", "-qm", "unmerged", cwd=clone)
        self.git("switch", "-q", "main", cwd=clone)
        # Amend triggers post-rewrite but must not trigger branch cleanup.
        (clone / "local").write_text("local work")
        self.git("add", "local", cwd=clone)
        self.git("commit", "-qm", "local", cwd=clone)
        self.git("commit", "--amend", "--no-edit", cwd=clone)
        self.assertIn(
            "old", self.git("branch", "--format=%(refname:short)", cwd=clone).splitlines()
        )
        (remote / "remote").write_text("remote work")
        self.git("add", "remote", cwd=remote)
        self.git("commit", "-qm", "remote", cwd=remote)
        self.git("fetch", "-q", cwd=clone)
        self.git("branch", "refused", "origin/main", cwd=clone)
        self.git("branch", "--set-upstream-to=unmerged", "refused", cwd=clone)
        self.git("-c", "pull.rebase=true", "pull", "-q", cwd=clone)
        branches = self.git("branch", "--format=%(refname:short)", cwd=clone).splitlines()
        self.assertNotIn("old", branches)
        for branch in ["main", "dev", "held", "unmerged", "refused"]:
            self.assertIn(branch, branches)
        self.git("branch", "old-merge", "origin/main", cwd=clone)
        (remote / "next").write_text("next")
        self.git("add", "next", cwd=remote)
        self.git("commit", "-qm", "next", cwd=remote)
        self.git("-c", "pull.rebase=false", "pull", "-q", "--no-edit", cwd=clone)
        self.assertNotIn(
            "old-merge", self.git("branch", "--format=%(refname:short)", cwd=clone).splitlines()
        )

    def test_cleanup_without_origin_is_a_noop(self):
        self.git("branch", "keep")
        subprocess.run(
            [str(self.repo / ".git/hooks/post-merge"), "0"], cwd=self.repo, env=self.env, check=True
        )
        self.assertIn("keep", self.git("branch", "--format=%(refname:short)").splitlines())

    def test_cleanup_with_dangling_origin_head_is_a_noop(self):
        self.git("branch", "keep")
        self.git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/deleted-main")
        for hook, args in (("post-merge", ["0"]), ("post-rewrite", ["rebase"])):
            with self.subTest(hook=hook):
                res = subprocess.run(
                    [str(self.repo / ".git/hooks" / hook), *args],
                    cwd=self.repo,
                    env=self.env,
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertIn("keep", self.git("branch", "--format=%(refname:short)").splitlines())

    def test_merge_cleanup_uses_branch_names_when_tags_collide(self):
        self.git("branch", "release")
        self.git("branch", "merged-feature")
        self.git("tag", "origin/release")
        self.git("tag", "merged-feature")
        self.git("switch", "-q", "release")
        self.git("commit", "--allow-empty", "-qm", "advance release")
        self.git("update-ref", "refs/remotes/origin/release", "HEAD")
        self.git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/release")
        self.git("switch", "-q", "main")

        self.git("merge", "--ff-only", "refs/remotes/origin/release")

        branches = self.git("for-each-ref", "--format=%(refname)", "refs/heads/")
        self.assertEqual(branches.splitlines(), ["refs/heads/main", "refs/heads/release"])
        tags = self.git("for-each-ref", "--format=%(refname)", "refs/tags/")
        self.assertEqual(
            tags.splitlines(), ["refs/tags/merged-feature", "refs/tags/origin/release"]
        )

    def test_manual_cleanup_uses_exact_branch_names_and_only_merged_tips(self):
        self.git("config", "include.path", str(ROOT / "symlinks/config/git/aliases"))
        self.git("branch", "release")
        self.git("tag", "release")
        self.git("switch", "-qc", "work-in-progress")
        self.git("commit", "--allow-empty", "-qm", "unmerged work")
        self.git("switch", "-q", "main")
        self.git("delete-merged")
        self.assertEqual(
            self.git("for-each-ref", "--format=%(refname)").splitlines(),
            [
                "refs/heads/main",
                "refs/heads/work-in-progress",
                "refs/tags/release",
            ],
        )

    def test_manual_cleanup_preserves_branches_when_enumeration_fails(self):
        self.git("config", "include.path", str(ROOT / "symlinks/config/git/aliases"))
        self.git("branch", "topic")
        real_git = shutil.which("git")
        bindir = self.root / "bin"
        bindir.mkdir()
        fake_git = bindir / "git"
        fake_git.write_text(
            '#!/bin/sh\nif [ "$1" = for-each-ref ]; then\n'
            "  printf 'topic\\n'\n  echo 'fixture: incomplete ref list' >&2\n  exit 1\nfi\n"
            f'exec {shlex.quote(real_git)} "$@"\n'
        )
        fake_git.chmod(0o755)
        result = subprocess.run(
            [real_git, "delete-merged"],
            cwd=self.repo,
            capture_output=True,
            env={**self.env, "GIT_EXEC_PATH": str(bindir)},
        )
        self.assertIn(b"fixture: incomplete ref list", result.stderr)
        self.assertEqual(self.git("branch", "--list", "topic"), "topic")
        self.assertNotEqual(result.returncode, 0)

    def test_manual_cleanup_preserves_origin_default_branch(self):
        self.git("config", "include.path", str(ROOT / "symlinks/config/git/aliases"))
        self.git("remote", "add", "origin", str(self.root / "remote"))
        self.git("update-ref", "refs/remotes/origin/trunk", "HEAD")
        self.git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/trunk")
        self.git("branch", "--track", "trunk", "origin/trunk")
        self.git("branch", "merged-feature")

        self.git("delete-merged")

        branches = self.git("for-each-ref", "--format=%(refname)", "refs/heads/")
        self.assertEqual(branches.splitlines(), ["refs/heads/main", "refs/heads/trunk"])

    def test_manual_cleanup_preserves_branches_when_origin_head_is_corrupt(self):
        self.git("config", "include.path", str(ROOT / "symlinks/config/git/aliases"))
        self.git("remote", "add", "origin", str(self.root / "remote"))
        self.git("update-ref", "refs/remotes/origin/trunk", "HEAD")
        self.git("branch", "--track", "trunk", "origin/trunk")
        self.git("branch", "merged-feature")
        (self.repo / ".git/refs/remotes/origin/HEAD").write_text("invalid ref\n")

        result = subprocess.run(
            ["git", "delete-merged"], cwd=self.repo, env=self.env, capture_output=True, text=True
        )

        branches = self.git("for-each-ref", "--format=%(refname)", "refs/heads/")
        self.assertEqual(
            branches.splitlines(),
            ["refs/heads/main", "refs/heads/merged-feature", "refs/heads/trunk"],
        )
        self.assertNotEqual(result.returncode, 0)


class CleanupTests(unittest.TestCase):
    def run_cleanup(self, home, name):
        unit = ROOT / f"symlinks/config/systemd/user/clean-{name}.service"
        for line in unit.read_text().splitlines():
            if line.startswith("ExecStart="):
                subprocess.run(
                    shlex.split(line.removeprefix("ExecStart=").replace("%h", str(home))),
                    check=True,
                )

    def test_screenshots_only_expire_old_top_level_capture_files(self):
        with tempfile.TemporaryDirectory(prefix="dotfiles-screenshots-") as tmp:
            home = Path(tmp)
            target = home / "screenshots"
            (target / "keep").mkdir(parents=True)
            (target / "empty").mkdir()
            expired = target / "20250101-010203-12345.png"
            expired.touch()
            (target / "keep" / expired.name).touch()
            (target / "20250101-010203-1.png").symlink_to(home / "outside")
            for name in ("renamed.png", "20250101-010203-x.png", "20250101-010203-2.jpg"):
                (target / name).touch()
            old = time.time() - 32 * 86400
            for path in target.rglob("*"):
                os.utime(path, (old, old), follow_symlinks=False)
            recent = target / "20250101-010203-3.png"
            recent.touch()
            before = set(target.rglob("*"))
            self.run_cleanup(home, "screenshots")
            self.assertEqual(set(target.rglob("*")), before - {expired})

    def test_retention_for_files_links_and_directories(self):
        with tempfile.TemporaryDirectory(prefix="dotfiles-cleanup-") as tmp:
            home = Path(tmp)
            target = home / "tmp"
            target.mkdir()
            oldtime = time.time() - 9 * 86400
            for age in ["old", "new"]:
                (target / f"{age}-file").write_text("fixture")
                (target / f"{age}-directory").mkdir()
                (target / f"{age}-link").symlink_to(home / "outside")
            for path in target.glob("old-*"):
                os.utime(path, (oldtime, oldtime), follow_symlinks=False)
            outside = home / "outside"
            outside.mkdir()
            (outside / "keep").write_text("outside the cleanup root")
            self.run_cleanup(home, "home-tmp")
            self.assertTrue(target.is_dir())
            self.assertTrue((outside / "keep").is_file())
            for kind in ["file", "directory", "link"]:
                # An old archive timestamp is not an old extraction.
                self.assertTrue(os.path.lexists(target / f"old-{kind}"))
                self.assertTrue(os.path.lexists(target / f"new-{kind}"))


def main(argv: list[str] | None = None) -> int:
    strict, remaining = pop_strict_flag(list(sys.argv[1:] if argv is None else argv))
    if remaining:
        print(f"ERROR: unexpected arguments: {' '.join(remaining)}", file=sys.stderr)
        return 2
    return run_test_cases(GitTemplatesTests, CleanupTests, strict=strict)


if __name__ == "__main__":
    raise SystemExit(main())
