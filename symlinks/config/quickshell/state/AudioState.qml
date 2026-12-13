import Quickshell.Services.Pipewire

AudioEndpoint {
    id: root
    nodes: Pipewire.nodes.values

    readonly property AudioEndpoint microphone: AudioEndpoint {
        nodes: root.nodes
        isInput: true
    }

    // Include apps using a non-default mic. Ignore playback and sink monitors.
    readonly property var captureLinks: Pipewire.linkGroups.values.filter(link =>
        microphone.deviceNodes.includes(link.source) && link.target && link.target.isStream && link.target.audio !== null)
    readonly property bool recording: Pipewire.ready && captureLinks.some(link => link.state === PwLinkState.Active)

    PwObjectTracker {
        objects: root.captureLinks
    }
}
