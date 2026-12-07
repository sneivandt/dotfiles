import QtQuick
import QtTest
import Quickshell
import Quickshell.Hyprland
import "../../../../symlinks/config/quickshell/overlays" as Overlays

Item {
    width: 640
    height: 480

    Component {
        id: reloadNoticeComponent

        Overlays.ReloadNotice {}
    }

    TestCase {
        name: "ReloadNotice"
        when: windowShown

        function initTestCase() {
            verify(Quickshell.testMode === true, "Run with -import tests/qml/mocks; live Quickshell services are forbidden.");
        }

        function init() {
            Quickshell.reset();
            Hyprland.reset();
            Quickshell.screens = [{ name: "DP-1", width: 1920, height: 1080 }];
            Hyprland.focusedMonitor = { name: "DP-1" };
        }

        function cleanup() {
            Quickshell.reset();
            Hyprland.reset();
        }

        function createNotice() {
            const notice = createTemporaryObject(reloadNoticeComponent, parent);
            verify(notice !== null);
            notice.contentItem.parent = parent;
            return notice;
        }

        function test_success_notice_renders_and_auto_hides() {
            const notice = createNotice();
            const timer = findChild(notice, "reloadAutoHideTimer");
            const header = findChild(notice.contentItem, "reloadNoticeHeader");
            const explanation = findChild(notice.contentItem, "reloadNoticeExplanation");
            const errorScroll = findChild(notice.contentItem, "reloadNoticeErrorScroll");
            const retry = findChild(notice.contentItem, "reloadNoticeRetryButton");
            verify(timer !== null && header !== null && explanation !== null && errorScroll !== null && retry !== null);
            timer.interval = 40;

            compare(notice.visible, false);
            notice.showResult("");

            compare(notice.visible, true);
            compare(notice.hasError, false);
            compare(header.title, "Quickshell reloaded");
            compare(header.subtitle, "Configuration is up to date.");
            compare(explanation.visible, false);
            compare(errorScroll.visible, false);
            compare(retry.visible, false);
            compare(timer.running, true);

            tryCompare(notice, "visible", false);
        }

        function test_failure_notice_displays_plain_error_bounds_height_and_retries() {
            const notice = createNotice();
            const timer = findChild(notice, "reloadAutoHideTimer");
            const header = findChild(notice.contentItem, "reloadNoticeHeader");
            const explanation = findChild(notice.contentItem, "reloadNoticeExplanation");
            const errorScroll = findChild(notice.contentItem, "reloadNoticeErrorScroll");
            const errorText = findChild(notice.contentItem, "reloadNoticeErrorText");
            const retry = findChild(notice.contentItem, "reloadNoticeRetryButton");
            const closeButton = findChild(notice.contentItem, "reloadNoticeCloseButton");
            verify(timer !== null && header !== null && explanation !== null && errorScroll !== null && errorText !== null && retry !== null && closeButton !== null);

            const lines = [];
            for (let i = 1; i <= 40; i++)
                lines.push("line " + i + ": <b>unexpected token</b> in shell.qml");
            const longError = lines.join("\n");

            notice.showResult(longError);

            compare(notice.visible, true);
            compare(notice.hasError, true);
            compare(header.title, "Reload failed");
            compare(header.subtitle, "");
            compare(explanation.visible, true);
            compare(errorScroll.visible, true);
            compare(retry.visible, true);
            compare(timer.running, false);
            compare(errorText.text, longError);
            compare(errorText.textFormat, TextEdit.PlainText);
            verify(notice.implicitWidth <= 480);
            verify(errorScroll.implicitHeight <= 300);
            verify(notice.implicitHeight <= notice.availableHeight);

            retry.triggered();
            compare(Quickshell.reloadCalls, [false]);

            closeButton.triggered();
            compare(notice.visible, false);
        }

        function test_hotplug_defers_and_restores_error_notice_only() {
            const notice = createNotice();
            const original = Quickshell.screens[0];

            notice.showResult("reload broke");
            compare(notice.visible, true);
            compare(notice.screen, original);

            // Disconnecting all screens hides the notice, then reconnecting restores error visibility.
            Quickshell.screens = [];
            compare(notice.visible, false);
            compare(notice.screen, null);

            const replacement = { name: "HDMI-1", width: 1280, height: 720 };
            Quickshell.screens = [replacement];
            compare(notice.visible, true);
            compare(notice.screen, replacement);

            // Dismissing prevents restoration on later screen churn.
            notice.dismiss();
            compare(notice.visible, false);
            Quickshell.screens = [];
            Quickshell.screens = [original];
            compare(notice.visible, false);

            // Success notice with no screens stays hidden even after a screen arrives.
            Quickshell.screens = [];
            notice.showResult("");
            compare(notice.visible, false);
            Quickshell.screens = [original];
            compare(notice.visible, false);
        }
    }
}
