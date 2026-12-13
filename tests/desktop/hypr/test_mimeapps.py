"""Query isolated GIO defaults without opening files or changing host associations."""

import shutil
import subprocess
import unittest

from script_test_support import SCRIPTS, ScriptFixture


@unittest.skipUnless(shutil.which("gio"), "Requires Gio")
class MimeAppsTests(ScriptFixture):
    def test_hyprland_defaults_override_generic_choices_only_in_hyprland(self):
        config = self.work / "config"
        config.mkdir()
        apps = self.work / "data/applications"
        apps.mkdir(parents=True)
        name = "hyprland-mimeapps.list"
        shutil.copyfile(SCRIPTS.parents[1] / name, config / name)
        defaults = {"application/pdf": "chromium.desktop", "image/png": "imv.desktop"}
        (config / "mimeapps.list").write_text(
            "[Default Applications]\n" + "".join(f"{mime}=other.desktop;\n" for mime in defaults)
        )
        for entry in [*defaults.values(), "other.desktop"]:
            (apps / entry).write_text(
                f"[Desktop Entry]\nType=Application\nName={entry}\nExec=/bin/true %f\n"
                "MimeType=application/pdf;image/png;\n"
            )
        for desktop in ("Hyprland", "Other"):
            for mime, handler in defaults.items():
                with self.subTest(desktop=desktop, mime=mime):
                    result = subprocess.run(
                        ["gio", "mime", mime],
                        env={
                            **self.env,
                            "LC_ALL": "C",
                            "XDG_CONFIG_HOME": str(config),
                            "XDG_CONFIG_DIRS": str(self.work / "etc"),
                            "XDG_DATA_HOME": str(apps.parent),
                            "XDG_DATA_DIRS": str(self.work / "share"),
                            "XDG_CURRENT_DESKTOP": desktop,
                        },
                        capture_output=True,
                        text=True,
                        timeout=10,
                        check=True,
                    )
                    expected = handler if desktop == "Hyprland" else "other.desktop"
                    self.assertTrue(result.stdout.splitlines()[0].endswith(expected), result.stdout)
