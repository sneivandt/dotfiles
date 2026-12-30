import QtQuick
import QtQuick.Controls
import "../lib/Theme.js" as Theme

ToolTip {
    id: root
    popupType: Popup.Window
    delay: 500
    timeout: 5000
    padding: 8
    // Qt 6.10 resizes open popup windows directly from the implicit width, truncating fractions.
    implicitWidth: Math.min(Math.ceil(implicitContentWidth + leftPadding + rightPadding), 460)
    font.family: Theme.font
    font.pixelSize: Theme.textSmall
    contentItem: Text {
        text: root.text
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font: root.font
        color: Theme.foreground
    }
    background: Rectangle {
        color: Theme.tooltipBackground
        radius: Theme.controlRadius
        border.width: 1
        border.color: Theme.border
    }
}
