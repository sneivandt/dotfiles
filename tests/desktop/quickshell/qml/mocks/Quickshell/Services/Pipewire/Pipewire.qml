pragma Singleton
import QtQml

QtObject {
    property bool ready: false
    property var defaultAudioSource: null
    property var preferredDefaultAudioSource: null
    property QtObject linkGroups: QtObject {
        property var values: []
    }
    property var defaultAudioSink: null
    property var preferredDefaultAudioSink: null
    property QtObject nodes: QtObject {
        property var values: []
    }
}
