import QtQuick
import QtTest
import Quickshell
import Quickshell.Services.Pipewire
import "../../../../symlinks/config/quickshell/state" as State
import "../../../../symlinks/config/quickshell/menus" as Menus
import "../../../../symlinks/config/quickshell/lib/Theme.js" as Theme

Item {
    Component {
        id: audioComponent
        State.AudioState {}
    }
    Component {
        id: volumeMenuComponent
        Menus.VolumeMenu {
            anchorItem: null
        }
    }
    Component {
        id: nodeComponent
        QtObject {
            property string name: "fixture-speaker"
            property string description: "Fixture speaker"
            property string nickname: ""
            property bool isSink: true
            property bool isStream: false
            property bool ready: true
            property QtObject audio: QtObject {
                property real volume: 0.5
                property bool muted: false
            }
        }
    }

    Component {
        id: linkComponent
        QtObject {
            property var source
            property var target
            property int state: PwLinkState.Paused
        }
    }

    TestCase {
        name: "AudioState"

        function initTestCase() {
            verify(Quickshell.testMode === true, "Run with inert mocks; live audio services are forbidden.");
        }

        function init() {
            Pipewire.ready = false;
            Pipewire.defaultAudioSource = null;
            Pipewire.preferredDefaultAudioSource = null;
            Pipewire.linkGroups.values = [];
            Pipewire.defaultAudioSink = null;
            Pipewire.preferredDefaultAudioSink = null;
            Pipewire.nodes.values = [];
        }

        property var menuUnderTest: null

        function createMenu(audio) {
            menuUnderTest = volumeMenuComponent.createObject(parent, { audio: audio });
            verify(menuUnderTest !== null);
            return menuUnderTest;
        }

        function cleanup() {
            if (menuUnderTest) {
                menuUnderTest.destroy();
                wait(0);
            }
            init();
        }

        function node(properties) {
            return createTemporaryObject(nodeComponent, parent, properties || {});
        }

        function make(nodes) {
            Pipewire.nodes.values = nodes;
            Pipewire.defaultAudioSink = nodes[0] || null;
            Pipewire.ready = true;
            return createTemporaryObject(audioComponent, parent);
        }

        function test_microphone_controls_switch_and_adjust_only_the_input() {
            const speaker = node();
            const mic = node({name: "mic", isSink: false});
            const headset = node({name: "headset", isSink: false});
            const audio = make([speaker, mic, headset]);
            Pipewire.defaultAudioSource = mic;
            const menu = createMenu(audio);
            menu.visible = true;
            findChild(menu, "volumeInputButton").triggered();
            compare(menu.endpoint, audio.microphone);
            compare(menu.endpoint.devices.length, 2);
            const slider = findChild(menu, "volumeSlider");
            slider.value = 0.7;
            slider.moved();
            fuzzyCompare(mic.audio.volume, 0.7, 0.001);
            menu.endpoint.toggleMuted();
            compare(mic.audio.muted, true);
            compare(speaker.audio.muted, false);
            compare(speaker.audio.volume, 0.5);

            menu.endpoint.selectDevice("headset");
            compare(Pipewire.preferredDefaultAudioSource, headset);
            compare(Pipewire.preferredDefaultAudioSink, null);
            compare(slider.enabled, false);
            Pipewire.defaultAudioSource = headset;
            compare(slider.enabled, true);
            compare(menu.endpoint.deviceId, "headset");
            Pipewire.nodes.values = [speaker];
            compare(slider.enabled, false);
            compare(audio.available, true);
        }

        function test_recording_tracks_active_capture_even_on_a_non_default_mic() {
            const speaker = node();
            const mic = node({name: "mic", isSink: false});
            const headset = node({name: "headset", isSink: false});
            const stream = node({name: "app", isStream: true});
            const audio = make([speaker, mic, headset, stream]);
            Pipewire.defaultAudioSource = mic;
            const menu = createMenu(audio);
            const inputTab = findChild(menu, "volumeInputButton");
            verify(inputTab !== null);
            const link = createTemporaryObject(linkComponent, parent, { source: headset, target: stream });
            Pipewire.linkGroups.values = [link];
            compare(audio.recording, false);
            compare(inputTab.badgeGlyph, "");
            link.state = PwLinkState.Active;
            compare(audio.recording, true);
            compare(inputTab.badgeGlyph, "\uf130");
            compare(inputTab.badgeColor, Qt.color(Theme.red));
            mic.audio.muted = true;
            compare(audio.recording, true);
            compare(inputTab.badgeGlyph, "\uf131");
            compare(inputTab.badgeColor, Qt.color(Theme.red));
            link.source = speaker;
            compare(audio.recording, false);
            compare(inputTab.badgeGlyph, "\uf131");
            compare(inputTab.badgeColor, Qt.color(Theme.yellow));
            link.source = headset;
            compare(audio.recording, true);
            Pipewire.linkGroups.values = [];
            compare(audio.recording, false);
            mic.audio.muted = false;
            compare(inputTab.badgeGlyph, "");
        }

        function test_reactive_volume_and_mute_follow_external_changes() {
            const sink = node();
            const audio = make([sink]);
            compare(audio.available, true);
            compare(audio.volume, 0.5);
            sink.audio.volume = 0.8;
            sink.audio.muted = true;
            compare(audio.volume, 0.8);
            compare(audio.muted, true);
            audio.setVolume(2);
            compare(sink.audio.volume, 1.5);
            audio.setVolume(-1);
            compare(sink.audio.volume, 0);
            audio.setVolume(NaN);
            compare(sink.audio.volume, 0);
            audio.toggleMuted();
            compare(sink.audio.muted, false);
        }

        function test_only_ready_outputs_are_selectable() {
            const speaker = node();
            const stream = node({
                name: "stream",
                isStream: true
            });
            const input = node({
                name: "input",
                isSink: false
            });
            const pending = node({
                name: "pending",
                ready: false
            });
            const audio = make([speaker, stream, input, pending]);
            compare(audio.devices.length, 2);
            compare(audio.devices[1].available, false);
            audio.selectDevice("pending");
            verify(audio.error.includes("no longer available"));
            compare(Pipewire.preferredDefaultAudioSink, null);
        }

        function test_output_switch_waits_for_server_and_blocks_writes() {
            const speaker = node();
            const headset = node({
                name: "headset",
                description: "Fixture headset"
            });
            const audio = make([speaker, headset]);
            audio.selectDevice("headset");
            compare(Pipewire.preferredDefaultAudioSink, headset);
            compare(audio.switchingDevice, true);
            compare(audio.deviceId, speaker.name);
            audio.setVolume(1);
            audio.toggleMuted();
            compare(speaker.audio.volume, 0.5);
            compare(speaker.audio.muted, false);
            Pipewire.defaultAudioSink = headset;
            compare(audio.switchingDevice, false);
            compare(audio.deviceName, "Fixture headset");
            audio.setVolume(0.7);
            compare(headset.audio.volume, 0.7);
            compare(speaker.audio.volume, 0.5);
        }

        function test_disconnected_target_and_service_loss_clear_pending_switch() {
            const speaker = node();
            const headset = node({
                name: "headset"
            });
            const audio = make([speaker, headset]);
            audio.selectDevice("headset");
            Pipewire.nodes.values = [speaker];
            compare(audio.switchingDevice, false);
            verify(audio.error.includes("disconnected"));
            audio.refresh();
            compare(audio.error, "");
            Pipewire.ready = false;
            compare(audio.available, false);
            compare(audio.volume, 0);
            verify(audio.error.includes("unavailable"));
            audio.setVolume(1);
            compare(speaker.audio.volume, 0.5);
            Pipewire.ready = true;
            compare(audio.available, true);
        }

        function test_missing_default_and_node_binding_are_unavailable() {
            const sink = node({
                ready: false
            });
            const audio = make([sink]);
            compare(audio.available, false);
            compare(audio.loading, true);
            sink.ready = true;
            compare(audio.available, true);
            Pipewire.defaultAudioSink = null;
            compare(audio.available, false);
            compare(audio.deviceId, "");
        }

        function test_switch_timeout_keeps_actual_device_and_allows_retry() {
            const speaker = node();
            const headset = node({
                name: "headset"
            });
            const audio = make([speaker, headset]);
            audio.selectDevice("headset");
            const deadline = findChild(audio, "audioSwitchDeadline");
            deadline.stop();
            deadline.triggered();
            compare(audio.switchingDevice, false);
            compare(audio.deviceId, speaker.name);
            verify(audio.error.includes("Could not switch"));
            audio.selectDevice("headset");
            compare(audio.switchingDevice, true);
            compare(audio.error, "");
        }

        function test_volume_menu_dismiss_button_only_shows_for_action_errors() {
            const speaker = node();
            const audio = createTemporaryObject(audioComponent, parent);
            const menu = createMenu(audio);
            menu.visible = true;
            const dismissButton = findChild(menu, "volumeDismissErrorButton");
            verify(dismissButton !== null);

            // PipeWire unavailable is not a dismissible action error.
            compare(Pipewire.ready, false);
            verify(audio.error.includes("unavailable"));
            compare(audio.actionError, "");
            compare(dismissButton.visible, false);

            // Action errors show a Dismiss button that clears the error cleanly.
            Pipewire.nodes.values = [speaker];
            Pipewire.defaultAudioSink = speaker;
            Pipewire.ready = true;
            audio.selectDevice("missing-sink");
            verify(audio.actionError.includes("no longer available"));
            compare(dismissButton.visible, true);
            compare(dismissButton.label, "Dismiss");
            dismissButton.triggered();
            compare(audio.actionError, "");
            compare(audio.error, "");
            compare(dismissButton.visible, false);
        }

        function test_device_list_shrinks_when_boost_warning_appears() {
            const speakers = [];
            for (let i = 0; i < 20; ++i)
                speakers.push(node({name: "speaker-" + i}));
            const menu = createMenu(make(speakers));
            menu.visible = true;
            menu.devicesExpanded = true;
            const scroll = findChild(menu, "volumeDeviceScroll");
            tryVerify(() => scroll.height > 0 && scroll.contentHeight > scroll.height);
            const normalHeight = scroll.height;
            speakers[0].audio.volume = 1.2;
            tryVerify(() => scroll.height > 0 && scroll.height < normalHeight);
            speakers[0].audio.volume = 0.5;
            tryCompare(scroll, "height", normalHeight);
        }

        function test_volume_menu_nominal_shortcut_and_mute_state() {
            const speaker = node();
            const audio = make([speaker]);
            const menu = createMenu(audio);
            menu.visible = true;
            const slider = findChild(menu, "volumeSlider");
            const nominal = findChild(menu, "volumeNominalButton");
            verify(slider !== null && nominal !== null);

            compare(slider.muted, false);
            speaker.audio.muted = true;
            compare(slider.muted, true);

            nominal.clicked();
            compare(speaker.audio.volume, 1.0);
        }
    }
}
