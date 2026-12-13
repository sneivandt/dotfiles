"""Exercise hardware playback shortcuts without contacting a real player."""

import unittest

from script_test_support import BASH, ScriptFixture

MOCKS = r"""
quickshell() {
    echo "$*" > "$HOME/ipc"
    return "$IPC_STATUS"
}
exec() { echo "$*"; }
"""


@unittest.skipUnless(BASH, "Requires Bash")
class MediaTests(ScriptFixture):
    def test_playerctl_only_when_ipc_unavailable(self):
        for action in ("play-pause", "previous", "next"):
            for status in ("0", "1"):
                with self.subTest(action=action, status=status):
                    result = self.run_script("media.sh", MOCKS, action, env={"IPC_STATUS": status})
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(
                        (self.work / "ipc").read_text().strip(), f"ipc call media control {action}"
                    )
                    self.assertEqual(
                        result.stdout, "" if status == "0" else f"playerctl {action}\n"
                    )
