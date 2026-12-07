import QtQuick
import QtTest
import "../../../../symlinks/config/quickshell/lib/ScreenSelection.js" as ScreenSelection

TestCase {
    name: "ScreenSelection"

    QtObject {
        id: dp1
        readonly property string name: "DP-1"
    }
    QtObject {
        id: hdmi1
        readonly property string name: "HDMI-A-1"
    }

    function test_prefers_focused_keeps_attached_current_and_handles_hotplug() {
        compare(ScreenSelection.select([], { name: "DP-1" }, dp1), null);
        compare(ScreenSelection.select([dp1, hdmi1], { name: "HDMI-A-1" }, dp1), hdmi1);
        compare(ScreenSelection.select([dp1, hdmi1], null, hdmi1), hdmi1);
        // Unplugging the previously assigned screen falls back to the remaining output.
        compare(ScreenSelection.select([hdmi1], { name: "DP-1" }, dp1), hdmi1);
        compare(ScreenSelection.select([hdmi1], null, dp1), hdmi1);
    }
}
