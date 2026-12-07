import QtQuick
import QtTest
import Quickshell
import Quickshell.Hyprland
import "../../../../symlinks/config/quickshell/overlays" as Overlays

Item {
    width: 640
    height: 480

    Component {
        id: audioStubComponent

        QtObject {
            property bool available: true
            property bool switchingOutput: false
            property string outputId: "sink-1"
            property real volume: 0.4
            property bool muted: false
        }
    }

    Component {
        id: osdComponent

        Overlays.Osd {}
    }

    TestCase {
        name: "Osd"
        when: windowShown

        function initTestCase() {
            verify(Quickshell.testMode === true, "Run with -import tests/qml/mocks; live Quickshell services are forbidden.");
        }

        function init() {
            Quickshell.reset();
            Hyprland.reset();
            const primary = { name: "DP-1", width: 1920, height: 1080 };
            Quickshell.screens = [primary];
            Hyprland.focusedMonitor = { name: "DP-1" };
        }

        function cleanup() {
            Quickshell.reset();
            Hyprland.reset();
        }

        function createOsd(props) {
            const audio = createTemporaryObject(audioStubComponent, parent);
            verify(audio !== null);
            const initProps = Object.assign({ audio: audio }, props || {});
            const osd = createTemporaryObject(osdComponent, parent, initProps);
            verify(osd !== null);
            return { osd: osd, audio: audio };
        }

        function findContent(osd) {
            const content = findChild(osd.contentItem, "osdContent");
            verify(content !== null);
            return content;
        }

        function test_show_formats_clamps_and_normalizes_inputs() {
            const ctx = createOsd();
            const osd = ctx.osd;
            const content = findContent(osd);

            compare(osd.visible, false);

            osd.show("volume", "135.4", "1");
            compare(osd.visible, true);
            compare(content.kind, "volume");
            compare(content.percent, 135);
            compare(content.muted, true);
            compare(content.clampedPercent, 135);
            compare(content.labelText, "Volume");
            compare(content.valueText, "Muted");
            tryCompare(osd, "reveal", 1);

            osd.show("brightness", 140, false);
            compare(content.kind, "brightness");
            compare(content.clampedPercent, 100);
            compare(content.labelText, "Brightness");
            compare(content.valueText, "100%");

            osd.show("brightness", -20, false);
            compare(content.clampedPercent, 0);
            compare(content.valueText, "0%");

            osd.show("microphone", "not-a-number", "true");
            compare(content.kind, "microphone");
            compare(content.percent, 0);
            compare(content.muted, true);
            compare(content.labelText, "Microphone");
            compare(content.valueText, "Muted");

            osd.show("unknown-kind", 55, false);
            compare(content.kind, "volume");
            compare(content.percent, 55);
            compare(content.muted, false);
            compare(content.labelText, "Volume");
            compare(content.valueText, "55%");
        }

        function test_suppress_audio_blocks_volume_osd_while_allowing_brightness() {
            const ctx = createOsd();
            const osd = ctx.osd;
            const audio = ctx.audio;
            const content = findContent(osd);

            // Initial baseline is 40%, unmuted; changing volume shows OSD.
            audio.volume = 0.55;
            compare(osd.visible, true);
            compare(content.kind, "volume");
            compare(content.percent, 55);
            osd.hide();
            tryCompare(osd, "visible", false);

            // While suppressAudio is true (e.g. VolumeMenu open), audio changes stay hidden.
            osd.suppressAudio = true;
            audio.volume = 0.7;
            audio.muted = true;
            compare(osd.visible, false);

            // Brightness OSD still displays while audio OSD is suppressed.
            osd.show("brightness", 65, false);
            compare(osd.visible, true);
            compare(content.kind, "brightness");
            compare(content.percent, 65);
            osd.hide();
            tryCompare(osd, "visible", false);

            // Output switching does not trigger a spurious OSD.
            osd.suppressAudio = false;
            audio.switchingOutput = true;
            audio.volume = 0.8;
            compare(osd.visible, false);
            audio.switchingOutput = false;
            audio.outputId = "sink-2";
            compare(osd.visible, false);

            // Subsequent change on the new output shows again.
            audio.volume = 0.45;
            compare(osd.visible, true);
            compare(content.kind, "volume");
            compare(content.percent, 45);
        }

        function test_hide_timer_and_screen_removal_dismiss_osd() {
            const ctx = createOsd();
            const osd = ctx.osd;
            const hideTimer = findChild(osd, "osdHideTimer");
            verify(hideTimer !== null);
            hideTimer.interval = 220;

            osd.show("volume", 50, false);
            compare(osd.visible, true);
            tryCompare(osd, "reveal", 1);
            tryCompare(osd, "visible", false);
            compare(osd.reveal, 0);

            // Hotplug removal of all screens immediately hides OSD.
            const secondary = { name: "HDMI-1", width: 2560, height: 1440 };
            Quickshell.screens = [Quickshell.screens[0], secondary];
            Hyprland.focusedMonitor = { name: "HDMI-1" };
            osd.show("brightness", 80, false);
            compare(osd.screen, secondary);
            compare(osd.visible, true);

            Quickshell.screens = [];
            compare(osd.visible, false);
            compare(osd.screen, null);

            // Calling show with no screens stays hidden.
            osd.show("brightness", 50, false);
            compare(osd.visible, false);
            compare(osd.screen, null);
        }
    }
}
