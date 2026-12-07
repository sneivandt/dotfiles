import QtQuick

QtObject {
    id: root

    property var screen: null
    property bool visible: true
    property color color: "transparent"
    property real implicitWidth: 0
    property real implicitHeight: 0
    property real width: (anchors.left && anchors.right && screen) ? screen.width : (implicitWidth > 0 ? implicitWidth : (screen ? screen.width : 1280))
    property real height: (anchors.top && anchors.bottom && screen) ? screen.height : (implicitHeight > 0 ? implicitHeight : (screen ? screen.height : 720))
    property int exclusiveZone: 0
    property int exclusionMode: ExclusionMode.Auto
    property QtObject mask
    property bool aboveWindows: true
    property bool focusable: false
    property PanelAnchors anchors: PanelAnchors {}
    property PanelMargins margins: PanelMargins {}
    readonly property Item contentItem: contentContainer
    default property alias contentData: contentContainer.data

    property Item _content: Item {
        id: contentContainer
        width: root.width
        height: root.height
        visible: root.visible
    }

    component PanelAnchors: QtObject {
        property bool top: false
        property bool bottom: false
        property bool left: false
        property bool right: false
    }

    component PanelMargins: QtObject {
        property real top: 0
        property real bottom: 0
        property real left: 0
        property real right: 0
    }
}
