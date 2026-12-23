import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../lib/Theme.js" as Theme

AbstractButton {
    id: root

    property string glyph: ""
    property color glyphColor: danger || selected ? accentColor : Theme.mutedStrong
    property string label: ""
    property string detail: ""
    property string trailing: ""
    property string trailingDetail: ""
    property color trailingDetailColor: Theme.mutedStrong
    property string badgeGlyph: ""
    property color badgeColor: Theme.mutedStrong
    property bool danger: false
    property bool selected: false
    property bool tab: false
    property bool showSelectionIndicator: selected && !tab
    property bool clickable: true
    property bool showChevron: true
    property bool centerLabel: false
    property color accentColor: danger ? Theme.red : Theme.blue
    property color accentBackground: danger ? Theme.redSoft : Theme.blueSoft
    property alias trailingItem: trailingSlot.data
    readonly property bool labelTruncated: labelText.truncated

    signal triggered()

    implicitHeight: tab ? 40 : (detail.length > 0 || trailingDetail.length > 0 ? 58 : 48)
    implicitWidth: tab ? 0 : 180
    padding: 10
    hoverEnabled: clickable
    focusPolicy: clickable || activeFocus ? Qt.StrongFocus : Qt.NoFocus
    opacity: enabled ? 1 : 0.45
    Accessible.role: tab ? Accessible.PageTab : Accessible.Button
    Accessible.selectable: tab
    Accessible.selected: tab && selected
    Accessible.name: label
    Accessible.description: detail
    onClicked: {
        if (clickable) {
            triggered();
        }
    }
    Keys.onReturnPressed: {
        if (clickable && enabled) {
            triggered();
        }
    }
    Keys.onEnterPressed: {
        if (clickable && enabled) {
            triggered();
        }
    }
    Keys.onDownPressed: event => {
        const next = nextItemInFocusChain(true);
        if (next && next !== root) {
            next.forceActiveFocus(Qt.TabFocusReason);
            event.accepted = true;
        }
    }
    Keys.onUpPressed: event => {
        const previous = nextItemInFocusChain(false);
        if (previous && previous !== root) {
            previous.forceActiveFocus(Qt.BacktabFocusReason);
            event.accepted = true;
        }
    }

    HoverHandler {
        cursorShape: root.clickable ? Qt.PointingHandCursor : Qt.ArrowCursor
    }

    background: Rectangle {
        radius: root.tab ? Theme.controlRadius : Theme.itemRadius
        color: root.clickable && root.down ? Theme.pressed : (root.tab && root.selected ? Theme.selected : (root.clickable && root.hovered ? Theme.hover : (root.selected ? root.accentBackground : "transparent")))
        border.width: root.visualFocus || (root.tab && root.selected) ? 1 : 0
        border.color: root.visualFocus && root.tab && root.selected ? Theme.foreground : root.accentColor

        Behavior on color {
            ColorAnimation {
                duration: Theme.animationFast
            }

        }

    }

    contentItem: RowLayout {
        spacing: 12

        Rectangle {
            visible: root.glyph.length > 0
            Layout.preferredWidth: 28
            Layout.preferredHeight: 28
            radius: Theme.controlRadius
            color: root.danger || root.selected ? root.accentBackground : Theme.raised

            Text {
                anchors.centerIn: parent
                text: root.glyph
                color: root.glyphColor
                font.family: Theme.iconFont
                font.pixelSize: 13
            }

        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 3

            Text {
                id: labelText

                Layout.fillWidth: true
                text: root.label
                textFormat: Text.PlainText
                color: root.danger ? Theme.red : Theme.foreground
                font.family: Theme.font
                font.pixelSize: Theme.textBody
                font.weight: root.selected || root.centerLabel ? Font.DemiBold : Font.Medium
                horizontalAlignment: root.centerLabel ? Text.AlignHCenter : Text.AlignLeft
                elide: Text.ElideRight
            }

            Text {
                visible: root.detail.length > 0
                Layout.fillWidth: true
                text: root.detail
                textFormat: Text.PlainText
                color: Theme.mutedStrong
                font.family: Theme.font
                font.pixelSize: Theme.textSmall
                horizontalAlignment: root.centerLabel ? Text.AlignHCenter : Text.AlignLeft
                elide: Text.ElideRight
            }

        }

        Text {
            visible: root.badgeGlyph.length > 0
            text: root.badgeGlyph
            color: root.badgeColor
            font.family: Theme.iconFont
            font.pixelSize: 11
        }

        RowLayout {
            visible: (root.selected && root.showSelectionIndicator) || root.trailing.length > 0 || root.trailingDetail.length > 0
            spacing: 6

            Text {
                objectName: "menuSelectionIndicator"
                visible: root.selected && root.showSelectionIndicator
                text: "\uf00c"
                color: root.accentColor
                font.family: Theme.iconFont
                font.pixelSize: 11
                Accessible.ignored: true
            }

            ColumnLayout {
                visible: root.trailing.length > 0 || root.trailingDetail.length > 0
                spacing: 3

                Text {
                    visible: root.trailing.length > 0
                    Layout.alignment: Qt.AlignRight
                    text: root.trailing
                    textFormat: Text.PlainText
                    color: root.selected ? root.accentColor : Theme.foreground
                    font.family: root.trailing.endsWith("%") ? Theme.mono : Theme.font
                    font.pixelSize: Theme.textBody
                }

                Text {
                    visible: root.trailingDetail.length > 0
                    Layout.alignment: Qt.AlignRight
                    text: root.trailingDetail
                    textFormat: Text.PlainText
                    color: root.trailingDetailColor
                    font.family: Theme.font
                    font.pixelSize: Theme.textSmall
                }

            }

        }

        Item {
            id: trailingSlot

            visible: children.length > 0
            implicitWidth: childrenRect.width
            implicitHeight: childrenRect.height
        }

        Text {
            visible: root.showChevron && root.clickable
            text: "\uf105"
            color: Theme.mutedStrong
            font.family: Theme.iconFont
            font.pixelSize: 11
        }

    }

}
