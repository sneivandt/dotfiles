import QtQuick
import Quickshell
import Quickshell.Services.Pipewire

Scope {
    id: root

    required property var nodes
    property bool isInput: false
    readonly property string direction: isInput ? "input" : "output"
    readonly property var device: isInput ? Pipewire.defaultAudioSource : Pipewire.defaultAudioSink
    readonly property var deviceNodes: nodes.filter(node => node.isSink !== isInput && !node.isStream && node.audio !== null)
    readonly property bool available: Pipewire.ready && device !== null && device.ready && device.audio !== null && deviceNodes.includes(device)
    readonly property real volume: available ? Math.max(0, Math.min(1.5, device.audio.volume)) : 0
    readonly property bool muted: available && device.audio.muted
    readonly property string deviceId: available ? device.name : ""
    readonly property string deviceName: available ? device.description || device.nickname || device.name : ""
    readonly property var devices: deviceNodes.map(node => ({
                id: node.name,
                name: node.description || node.nickname || node.name,
                detail: "",
                available: Pipewire.ready && node.ready
            }))
    readonly property bool loading: !Pipewire.ready || (device !== null && !device.ready)
    readonly property bool switchingDevice: _requestedDevice !== ""
    readonly property bool busy: loading || switchingDevice
    readonly property string actionError: _actionError
    readonly property string error: _actionError || (!Pipewire.ready ? "Audio service unavailable; waiting for PipeWire." : "")
    property string _requestedDevice: ""
    property string _actionError: ""

    // Bind device audio properties once for the shared service, across all screens.
    PwObjectTracker {
        objects: root.deviceNodes
    }

    function clearError() {
        _actionError = "";
    }

    function refresh() {
        // PipeWire pushes state changes; menu-open needs no subprocess.
        clearError();
    }

    function setVolume(value) {
        if (available && !switchingDevice && Number.isFinite(value)) {
            _actionError = "";
            device.audio.volume = Math.max(0, Math.min(1.5, value));
        }
    }

    function toggleMuted() {
        if (available && !switchingDevice) {
            _actionError = "";
            device.audio.muted = !device.audio.muted;
        }
    }

    function selectDevice(id) {
        if (!Pipewire.ready || switchingDevice)
            return;
        const node = deviceNodes.find(item => item.name === id && item.ready);
        if (!node) {
            _actionError = "That " + direction + " is no longer available.";
            return;
        }
        _actionError = "";
        if (id === deviceId)
            return;
        _requestedDevice = id;
        switchDeadline.restart();
        if (isInput)
            Pipewire.preferredDefaultAudioSource = node;
        else
            Pipewire.preferredDefaultAudioSink = node;
        settleSwitch();
    }

    function settleSwitch() {
        if (!_requestedDevice)
            return;
        if (deviceId === _requestedDevice) {
            _requestedDevice = "";
            switchDeadline.stop();
        } else if (!Pipewire.ready || !deviceNodes.some(node => node.name === _requestedDevice && node.ready)) {
            _requestedDevice = "";
            switchDeadline.stop();
            _actionError = "That " + direction + " was disconnected.";
        }
    }

    onDeviceIdChanged: settleSwitch()
    onDevicesChanged: settleSwitch()

    Timer {
        id: switchDeadline
        objectName: "audioSwitchDeadline"
        interval: 5000
        onTriggered: {
            root._requestedDevice = "";
            root._actionError = "Could not switch audio " + root.direction + ". Try another device.";
        }
    }
}
