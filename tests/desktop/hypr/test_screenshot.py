"""Mock capture/clipboard commands; files stay inside a checkout-owned fixture."""

from concurrent.futures import ThreadPoolExecutor
import shutil
import unittest

from script_test_support import BASH, ScriptFixture

MOCKS = r"""
command() {
    if [ "$1" = "-v" ]; then
        case "$2" in
            grim) [ "${NO_GRIM:-0}" = 0 ]; return ;;
            notify-send) [ "${NO_NOTIFY:-0}" = 0 ]; return ;;
            slurp) [ "${NO_SLURP:-0}" = 0 ]; return ;;
        esac
    fi
    builtin command "$@"
}
slurp() {
    [ "${CANCEL:-0}" = 0 ] || return 1
    : > "$HOME/selected"
    if [ "${COLLISION:-0}" = 1 ]; then
        mkdir -p "$HOME/screenshots"
        printf 'existing' > "$HOME/screenshots/fixture-timestamp-$$.png"
    fi
    printf '1,2 30x40\n'
}
hyprctl() {
    [ "$*" = "-j monitors" ] || return 1
    printf '%s\n' "$MONITORS"
    return "${MONITOR_STATUS:-0}"
}
date() {
    if [ "${EXPECT_SELECTION:-1}" = 1 ]; then
        [ -f "$HOME/selected" ] || return 1
    fi
    printf 'fixture-timestamp\n'
}
grim() {
    printf '%s\n' "$@" > "$HOME/arguments-$$"
    printf 'image' > "${@: -1}"
    [ "${CAPTURE_FAIL:-0}" = 0 ]
}
notify-send() {
    printf '%s\n' "$@" > "$HOME/notification-$$"
    return "${NOTIFY_STATUS:-0}"
}
wl-copy() {
    cat > "$HOME/clipboard-$$"
    [ "${CLIPBOARD_FAIL:-0}" = 0 ]
}
"""


@unittest.skipUnless(BASH, "Requires Bash (Git Bash on Windows)")
class ScreenshotTests(ScriptFixture):
    def capture(self, **env):
        return self.run_script("screenshot.sh", MOCKS, env=env)

    def images(self):
        return list((self.work / "screenshots").glob("*.png"))

    def test_concurrent_same_second_captures_are_distinct(self):
        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(lambda _: self.capture(), range(2)))
        for result in results:
            self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(self.images()), 2)
        for image in self.images():
            self.assertEqual(image.read_text(), "image")
        for arguments in self.work.glob("arguments-*"):
            self.assertEqual(arguments.read_text().splitlines()[:2], ["-g", "1,2 30x40"])

    def test_existing_destination_is_not_overwritten(self):
        result = self.capture(COLLISION="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual([image.read_text() for image in self.images()], ["existing"])
        self.assertEqual(list(self.work.glob("arguments-*")), [])

    def test_cancellation_creates_no_destination(self):
        result = self.capture(CANCEL="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.work / "screenshots").exists())
        self.assertEqual(list(self.work.glob("notification-*")), [])

    def test_failed_capture_removes_partial_image(self):
        result = self.capture(CAPTURE_FAIL="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.images(), [])
        self.assertEqual(list(self.work.glob("clipboard-*")), [])
        self.assertEqual(list(self.work.glob("notification-*")), [])

    def test_clipboard_failure_keeps_successful_capture(self):
        result = self.capture(CLIPBOARD_FAIL="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([image.read_text() for image in self.images()], ["image"])

    def test_success_feedback_includes_clipboard_status_and_path(self):
        result = self.capture()
        self.assertEqual(result.returncode, 0, result.stderr)
        notification = next(self.work.glob("notification-*")).read_text()
        self.assertIn("Screenshot saved and copied", notification)
        # Git Bash uses /d/... while Python uses D:\... on Windows.
        # Compare the actual capture argument with the notification argument.
        capture_path = next(self.work.glob("arguments-*")).read_text().splitlines()[-1]
        self.assertEqual(capture_path.replace("\\", "/").split("/")[-1], self.images()[0].name)
        self.assertEqual(notification.splitlines()[-1], capture_path)

    def test_clipboard_failure_feedback_is_accurate(self):
        result = self.capture(CLIPBOARD_FAIL="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        notification = next(self.work.glob("notification-*")).read_text()
        self.assertIn("clipboard unavailable", notification)
        self.assertNotIn("saved and copied", notification)

    def test_notifications_are_optional(self):
        for env in ({"NO_NOTIFY": "1"}, {"NOTIFY_STATUS": "1"}):
            with self.subTest(env=env):
                result = self.capture(**env)
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_missing_selector_never_captures_desktop(self):
        result = self.capture(NO_SLURP="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("slurp", next(self.work.glob("notification-*")).read_text())
        self.assertFalse((self.work / "screenshots").exists())
        self.assertEqual(list(self.work.glob("clipboard-*")), [])

    @unittest.skipUnless(shutil.which("jq"), "Requires jq")
    def test_only_focused_monitor_is_captured(self):
        monitors = '[{"name":"DP-1","focused":false},{"name":"DP-2","focused":true}]'
        env = {"EXPECT_SELECTION": "0", "MONITORS": monitors}
        for payload, status in [("[]", "0"), ("invalid", "0"), (monitors, "1")]:
            result = self.run_script(
                "screenshot.sh",
                MOCKS,
                "monitor",
                env={**env, "MONITORS": payload, "MONITOR_STATUS": status},
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(list(self.work.glob("arguments-*")), [])
        result = self.run_script("screenshot.sh", MOCKS, "monitor", env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        arguments = next(self.work.glob("arguments-*")).read_text().splitlines()
        self.assertEqual(arguments[:-1], ["-o", "DP-2"])
        self.assertFalse((self.work / "selected").exists())

    def test_explicit_desktop_bypasses_selection(self):
        result = self.run_script("screenshot.sh", MOCKS, "desktop", env={"EXPECT_SELECTION": "0"})
        self.assertFalse((self.work / "selected").exists())
        self.assertEqual(result.returncode, 0, result.stderr)
        arguments = next(self.work.glob("arguments-*")).read_text().splitlines()
        self.assertEqual(len(arguments), 1)
        self.assertEqual([image.read_text() for image in self.images()], ["image"])

    def test_missing_grim_does_not_create_directory(self):
        result = self.capture(NO_GRIM="1")
        self.assertEqual(result.returncode, 1)
        self.assertIn("grim not found", result.stderr)
        self.assertFalse((self.work / "screenshots").exists())
        self.assertIn("grim", next(self.work.glob("notification-*")).read_text())


if __name__ == "__main__":
    unittest.main()
