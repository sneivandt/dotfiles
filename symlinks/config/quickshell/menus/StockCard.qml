import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../lib/Theme.js" as Theme

FocusScope {
    id: root

    required property var quote
    property date currentDate: new Date()
    property int staleAfterSeconds: 15 * 60
    property bool expanded: false
    property real expansionProgress: expanded ? 1 : 0
    readonly property bool stale: !Number.isFinite(Number(quote.updated)) || Number(quote.updated) <= 0 || currentDate.getTime() / 1000 - Number(quote.updated) >= staleAfterSeconds
    readonly property color accentColor: Number(quote.change) === 0 ? Theme.mutedStrong : (quote.change > 0 ? Theme.green : Theme.red)

    signal triggered()

    function price(value) {
        return Number(value).toLocaleString(Qt.locale("en_US"), "f", 2);
    }

    function percent(value) {
        const number = Number(value);
        return (number >= 0 ? "+" : "") + number.toFixed(2) + "%";
    }

    implicitHeight: summary.height + details.implicitHeight * expansionProgress
    height: implicitHeight
    clip: true

    Rectangle {
        anchors.fill: parent
        radius: Theme.itemRadius
        color: root.expansionProgress > 0 ? Theme.raised : "transparent"
        border.width: summary.visualFocus ? 1 : (root.expansionProgress > 0 ? 1 : 0)
        border.color: summary.visualFocus ? Theme.blue : Theme.borderSubtle
    }

    AbstractButton {
        id: summary

        width: parent.width
        height: 58
        padding: Theme.spacing
        hoverEnabled: true
        focusPolicy: Qt.StrongFocus
        Accessible.name: root.quote.symbol + ", " + root.quote.prefix + root.price(root.quote.price) + ", " + root.percent(root.quote.change)
        Accessible.description: root.expanded ? "Hide price history" : "Show price history"
        onClicked: root.triggered()
        Keys.onReturnPressed: (event) => {
            if (!event.isAutoRepeat)
                root.triggered();

        }
        Keys.onEnterPressed: (event) => {
            if (!event.isAutoRepeat)
                root.triggered();

        }
        Keys.onDownPressed: (event) => {
            const next = nextItemInFocusChain(true);
            if (next && next !== summary) {
                next.forceActiveFocus(Qt.TabFocusReason);
                event.accepted = true;
            }
        }
        Keys.onUpPressed: (event) => {
            const previous = nextItemInFocusChain(false);
            if (previous && previous !== summary) {
                previous.forceActiveFocus(Qt.BacktabFocusReason);
                event.accepted = true;
            }
        }

        HoverHandler {
            cursorShape: Qt.PointingHandCursor
        }

        background: Rectangle {
            radius: Theme.itemRadius
            color: summary.down ? Theme.pressed : (summary.hovered ? Theme.hover : (root.expanded ? Theme.blueSoft : "transparent"))

            Rectangle {
                visible: root.expansionProgress > 0
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.leftMargin: Theme.spacing
                anchors.rightMargin: Theme.spacing
                height: 1
                color: Theme.borderSubtle
                opacity: root.expansionProgress
            }

            Behavior on color {
                ColorAnimation {
                    duration: Theme.animationFast
                }
            }
        }

        contentItem: RowLayout {
            spacing: Theme.spacing

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                Text {
                    Layout.fillWidth: true
                    text: root.quote.symbol
                    color: Theme.foreground
                    font.family: Theme.font
                    font.pixelSize: Theme.textBody
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }

                Text {
                    Layout.fillWidth: true
                    text: root.quote.name + (root.stale ? " · stale" : "")
                    color: Theme.mutedStrong
                    font.family: Theme.font
                    font.pixelSize: Theme.textSmall
                    elide: Text.ElideRight
                    textFormat: Text.PlainText
                }

            }

            StockChart {
                id: sparkline
                objectName: "stockSparkline"
                Layout.preferredWidth: 76
                Layout.preferredHeight: 32
                visible: details.hasHistory && root.width >= 320 && !root.expanded
                compact: true
                values: root.quote.history || []
                accentColor: details.accentColor
                accentBackground: details.accentBackground
            }

            ColumnLayout {
                Layout.fillWidth: false
                Layout.preferredWidth: sparkline.visible ? 108 : -1
                spacing: 2

                Text {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignRight
                    fontSizeMode: Text.HorizontalFit
                    minimumPixelSize: 10
                    elide: Text.ElideRight
                    text: root.quote.prefix + root.price(root.quote.price)
                    color: Theme.foreground
                    font.family: Theme.mono
                    font.pixelSize: Theme.textBody
                    font.weight: Font.DemiBold
                }

                Text {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignRight
                    elide: Text.ElideRight
                    text: root.percent(root.quote.change)
                    color: root.accentColor
                    font.family: Theme.mono
                    font.pixelSize: Theme.textSmall
                }

            }

            Text {
                text: "\uf107"
                color: root.expanded || summary.hovered || summary.visualFocus ? Theme.blue : Theme.mutedStrong
                font.family: Theme.iconFont
                font.pixelSize: Theme.textSmall
                rotation: root.expansionProgress * 180
            }

        }

    }

    StockDetails {
        id: details

        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: summary.bottom
        height: implicitHeight
        visible: root.expansionProgress > 0
        opacity: root.expansionProgress
        quote: root.quote
    }

    Behavior on expansionProgress {
        NumberAnimation {
            duration: Theme.animationNormal
            easing.type: Easing.OutCubic
        }

    }

}
