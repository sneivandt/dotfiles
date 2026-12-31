"""Run the real lock script with shell-only mocks; never start a locker or service."""

import os
from pathlib import Path
import re
import shutil
import subprocess
import unittest

from script_test_support import ScriptFixture

SCRIPT = Path(__file__).resolve().parents[3] / "symlinks/config/hypr/scripts/lock-screen.sh"
BASH = shutil.which("bash")
MOCKS = r"""
exec 3>&2
pidof() { printf 'FOREIGN_PIDOF\n' >&3; printf '424242\n'; return 0; }
id() { printf '1000\n'; }
pgrep() {
    printf 'PGREP %s\n' "$*" >&3
    if builtin [ "$CURRENT_LOCKER" = 1 ]; then
        printf '12345\n'
        return 0
    fi
    return 1
}
systemctl() {
    printf 'SYSTEMCTL %s\n' "$*" >&3
    case "$*" in
        *" show -p ActiveState --value hyprlock.service")
            printf '%s\n' "${SERVICE_STATE:-inactive}"
            return 0
            ;;
        *" reset-failed hyprlock.service")
            return 0
            ;;
        *) return 1 ;;
    esac
}
systemd-run() { printf 'Unexpected direct launcher invocation\n' >&2; return 99; }
logger() { printf 'LOGGER %s\n' "$*" >&2; }
function [ {
    if builtin [ "$#" -eq 4 ] && builtin [ "$1" = "!" ] && builtin [ "$2" = "-x" ] && builtin [ "$3" = "/usr/bin/hyprlock" ]; then
        return 1
    fi
    builtin [ "$@"
}
exec() { printf '%s\n' "$@"; }
"""


@unittest.skipUnless(BASH, "Requires Bash (Git Bash on Windows)")
class LockBatteryTests(ScriptFixture):
    def test_only_discharging_system_batteries_are_visible(self):
        for name, scope, status, level in [
            ("BAT0", "System", "Discharging", 43),
            ("BAT1", "System", "Charging", 81),
            ("mouse", "Device", "Discharging", 17),
        ]:
            supply = self.work / name
            supply.mkdir()
            for key, value in (
                ("type", "Battery"),
                ("scope", scope),
                ("status", status),
                ("capacity", str(level)),
            ):
                (supply / key).write_text(value + "\n", encoding="utf-8")
        env = {"POWER_SUPPLY_DIR": str(self.work)}
        result = self.run_script("lock-battery.sh", "", env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "Battery 43%\n")
        (self.work / "BAT0/status").write_text("Full\n", encoding="utf-8")
        result = self.run_script("lock-battery.sh", "", env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")


class HyprlockConfigTests(unittest.TestCase):
    def test_display_wake_does_not_require_images_or_animations(self):
        config = (SCRIPT.parent.parent / "hyprlock.conf").read_text(encoding="utf-8")
        backgrounds = re.findall(r"(?ms)^background \{\n(.*?)^\}", config)
        self.assertTrue(backgrounds)
        for background in backgrounds:
            self.assertRegex(background, r"(?m)^\s*color\s*=\s*\S+")
            self.assertNotRegex(background, r"(?m)^\s*path\s*=")
        self.assertRegex(config, r"(?m)^animations \{\s*enabled\s*=\s*false\s*\}")


class HypridleConfigTests(unittest.TestCase):
    def test_suspend_waits_for_lock_notification_with_wrapper(self):
        config = (SCRIPT.parent.parent / "hypridle.conf").read_text(encoding="utf-8")
        general = re.search(r"(?ms)^general \{\n(.*?)^\}", config)
        self.assertIsNotNone(general)
        self.assertRegex(general[1], r"(?m)^\s*inhibit_sleep\s*=\s*3\s*$")
        self.assertRegex(
            general[1],
            r"(?m)^\s*lock_cmd\s*=\s*~/.config/hypr/scripts/lock-screen\.sh\s*$",
        )
        self.assertRegex(general[1], r"(?m)^\s*before_sleep_cmd\s*=\s*loginctl lock-session\s*$")


@unittest.skipUnless(BASH, "Requires Bash (Git Bash on Windows)")
class LockScreenTests(unittest.TestCase):
    def run_script(self, current_locker=False, service_state="inactive"):
        result = subprocess.run(
            [BASH, "--noprofile", "--norc", "-s"],
            input=MOCKS + SCRIPT.read_text(encoding="utf-8"),
            encoding="utf-8",
            capture_output=True,
            timeout=10,
            env={
                **os.environ,
                "BASH_ENV": "",
                "ENV": "",
                "CURRENT_LOCKER": str(int(current_locker)),
                "SERVICE_STATE": service_state,
            },
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("PGREP -u 1000 -x hyprlock\n", result.stderr)
        self.assertNotIn("FOREIGN_PIDOF", result.stderr)
        return result

    def test_foreign_locker_does_not_suppress_current_user_lock(self):
        result = self.run_script()
        self.assertIn(
            "SYSTEMCTL --user show -p ActiveState --value hyprlock.service\n",
            result.stderr,
        )
        self.assertNotIn("reset-failed", result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            [
                "systemd-run",
                "--user",
                "--quiet",
                "--collect",
                "--unit=hyprlock",
                "--property=Type=exec",
                "--property=PartOf=graphical-session.target",
                "--property=Before=graphical-session.target",
                "--property=Slice=session.slice",
                "--property=NoNewPrivileges=no",
                "--property=Restart=on-abnormal",
                "--property=RestartSec=1",
                "/usr/bin/hyprlock",
                "--no-fade-in",
            ],
        )

    def test_current_user_locker_is_not_started_twice(self):
        result = self.run_script(current_locker=True)
        self.assertEqual(result.stdout, "")
        self.assertNotIn("SYSTEMCTL", result.stderr)

    def test_active_or_activating_service_is_not_started_twice(self):
        for state in ("active", "activating"):
            with self.subTest(state=state):
                result = self.run_script(service_state=state)
                self.assertIn(
                    "SYSTEMCTL --user show -p ActiveState --value hyprlock.service\n",
                    result.stderr,
                )
                self.assertEqual(result.stdout, "")

    def test_failed_service_is_reset_before_starting_transient_unit(self):
        result = self.run_script(service_state="failed")
        self.assertIn(
            "SYSTEMCTL --user show -p ActiveState --value hyprlock.service\n",
            result.stderr,
        )
        self.assertIn(
            "SYSTEMCTL --user reset-failed hyprlock.service\n",
            result.stderr,
        )
        self.assertEqual(result.stdout.splitlines()[0], "systemd-run")


if __name__ == "__main__":
    unittest.main()
