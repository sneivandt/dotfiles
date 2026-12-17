pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../components"
import "../lib/Theme.js" as Theme

ShellPopup {
    id: root

    required property var audio
    property bool devicesExpanded: false
    property bool showInput: false
    readonly property var endpoint: showInput ? audio.microphone : audio
    readonly property string direction: showInput ? "input" : "output"
    readonly property string levelName: showInput ? "Microphone gain" : "Output volume"
    readonly property string deviceIcon: showInput ? (endpoint.muted ? "\uf131" : "\uf130") : (endpoint.muted ? "\uf6a9" : "\uf028")

    onShowInputChanged: devicesExpanded = false

    onVisibleChanged: {
        if (visible) {
            audio.refresh();
            audio.microphone.refresh();
            levelSlider.forceActiveFocus();
        } else {
            showInput = false;
        }
    }

    ColumnLayout {
        width: parent.width
        spacing: Theme.spacing

        RowLayout {
            id: directionRow

            Layout.fillWidth: true
            spacing: Theme.spacing

            MenuButton {
                objectName: "volumeOutputButton"
                Layout.fillWidth: true
                label: "Output"
                selected: !root.showInput
                tab: true
                centerLabel: true
                showChevron: false
                onTriggered: root.showInput = false
            }

            MenuButton {
                objectName: "volumeInputButton"
                Layout.fillWidth: true
                label: "Microphone"
                badgeGlyph: root.audio.microphone.muted ? "\uf131" : (root.audio.recording ? "\uf130" : "")
                badgeColor: root.audio.recording ? Theme.red : Theme.yellow
                selected: root.showInput
                tab: true
                centerLabel: true
                showChevron: false
                onTriggered: root.showInput = true
            }
        }

        MenuHeader {
            id: header

            Layout.fillWidth: true
            title: root.levelName
            subtitle: root.endpoint.deviceName || (root.endpoint.loading ? "Finding devices..." : "No " + root.direction + " device")
            icon: root.deviceIcon
            accentColor: root.endpoint.muted ? Theme.red : Theme.blue
            accentBackground: root.endpoint.muted ? Theme.redSoft : Theme.blueSoft
        }

        RowLayout {
            id: readoutRow

            Layout.fillWidth: true
            spacing: Theme.spacing

            Text {
                objectName: "volumePercentLabel"
                Layout.fillWidth: true
                text: root.endpoint.available ? Math.round(levelSlider.value * 100) + "%" : "--"
                color: !root.endpoint.available || root.endpoint.muted ? Theme.mutedStrong : (levelSlider.value > 1 ? Theme.purple : Theme.foreground)
                font.family: Theme.font
                font.pixelSize: 30
                font.weight: Font.DemiBold
                Accessible.name: root.endpoint.available ? root.levelName + " " + text : root.levelName + " unavailable"
            }

            Text {
                text: root.endpoint.muted ? "Muted" : levelSlider.value > 1 ? "Boost" : ""
                color: root.endpoint.muted ? Theme.red : Theme.purple
                font.family: Theme.font
                font.pixelSize: Theme.textBody
            }

            MenuIconButton {
                enabled: root.endpoint.available && !root.endpoint.switchingDevice
                glyph: root.deviceIcon
                tooltip: (root.endpoint.muted ? "Unmute " : "Mute ") + root.direction
                selected: root.endpoint.muted
                accentColor: root.endpoint.muted ? Theme.red : Theme.blue
                accentBackground: root.endpoint.muted ? Theme.redSoft : Theme.blueSoft
                onTriggered: root.endpoint.toggleMuted()
            }
        }

        VolumeSlider {
            id: levelSlider
            objectName: "volumeSlider"
            Accessible.name: root.levelName

            Layout.fillWidth: true
            muted: root.endpoint.muted
            enabled: root.endpoint.available && !root.endpoint.switchingDevice
            onMoved: root.endpoint.setVolume(levelSlider.snapDetent())

            Binding {
                target: levelSlider
                property: "value"
                value: root.endpoint.volume
                when: !levelSlider.pressed
            }
        }

        Item {
            id: scaleRow

            Layout.fillWidth: true
            implicitHeight: nominalButton.implicitHeight

            Text {
                id: scaleStart

                anchors.verticalCenter: parent.verticalCenter
                text: "0%"
                color: Theme.mutedStrong
                font.family: Theme.font
                font.pixelSize: Theme.textSmall
            }

            AbstractButton {
                id: nominalButton
                objectName: "volumeNominalButton"

                x: levelSlider.leftPadding + levelSlider.handle.width / 2 + (levelSlider.availableWidth - levelSlider.handle.width) * 2 / 3 - width / 2
                padding: 2
                hoverEnabled: true
                enabled: root.endpoint.available && !root.endpoint.switchingDevice
                focusPolicy: Qt.StrongFocus
                Accessible.name: "Set volume to 100 percent"
                onClicked: root.endpoint.setVolume(1.0)
                Keys.onReturnPressed: root.endpoint.setVolume(1.0)
                Keys.onEnterPressed: root.endpoint.setVolume(1.0)

                HoverHandler {
                    cursorShape: nominalButton.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                }

                background: Rectangle {
                    radius: 4
                    color: nominalButton.down ? Theme.pressed : (nominalButton.hovered ? Theme.hover : "transparent")
                    border.width: nominalButton.visualFocus ? 1 : 0
                    border.color: Theme.cyan
                }

                contentItem: Text {
                    text: "100%"
                    color: Theme.cyan
                    font.family: Theme.font
                    font.pixelSize: Theme.textSmall
                    font.weight: nominalButton.hovered ? Font.DemiBold : Font.Normal
                }
            }

            Text {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: "150%"
                color: Theme.mutedStrong
                font.family: Theme.font
                font.pixelSize: Theme.textSmall
            }
        }

        MenuBanner {
            id: boostBanner

            Layout.fillWidth: true
            visible: root.endpoint.available && !root.endpoint.muted && levelSlider.value > 1
            tone: "warning"
            text: "Above 100% may distort audio."
        }

        MenuButton {
            id: deviceToggle
            objectName: "volumeDeviceToggle"

            Layout.fillWidth: true
            Layout.topMargin: 4
            label: root.showInput ? "Input device" : "Output device"
            trailing: root.devicesExpanded ? "Hide" : "Choose"
            glyph: "\uf390"
            selected: root.devicesExpanded
            showSelectionIndicator: false
            showChevron: false
            Accessible.description: root.devicesExpanded ? "Hide devices" : "Choose the default " + root.direction + " device"
            onTriggered: root.devicesExpanded = !root.devicesExpanded

            trailingItem: Text {
                text: "\uf107"
                color: root.devicesExpanded || deviceToggle.hovered || deviceToggle.visualFocus ? Theme.blue : Theme.mutedStrong
                font.family: Theme.iconFont
                font.pixelSize: Theme.textSmall
                rotation: root.devicesExpanded ? 180 : 0

                Behavior on rotation {
                    NumberAnimation {
                        duration: Theme.animationFast
                        easing.type: Easing.OutCubic
                    }
                }
            }
        }

        ScrollView {
            id: deviceScroll

            readonly property real fixedChromeHeight: directionRow.implicitHeight + header.implicitHeight + readoutRow.implicitHeight + levelSlider.implicitHeight + scaleRow.implicitHeight + deviceToggle.implicitHeight + (boostBanner.visible ? boostBanner.implicitHeight + Theme.spacing : 0) + (statusBanner.visible ? statusBanner.implicitHeight + Theme.spacing : 0) + (dismissErrorButton.visible ? dismissErrorButton.implicitHeight + Theme.spacing : 0) + Theme.spacing * 6 + 4

            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(deviceList.implicitHeight, Math.max(58, root.availableContentHeight - fixedChromeHeight))
            visible: root.devicesExpanded && root.endpoint.devices.length > 0
            clip: true
            contentWidth: availableWidth
            ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
            ScrollBar.vertical: ShellScrollBar {}

            ColumnLayout {
                id: deviceList

                width: deviceScroll.availableWidth
                spacing: 2

                Repeater {
                    model: root.endpoint.devices

                    MenuButton {
                        id: deviceButton

                        required property var modelData

                        Layout.fillWidth: true
                        label: modelData.name
                        detail: modelData.available ? modelData.detail : "Disconnected"
                        trailing: selected ? "Active" : ""
                        selected: modelData.id === root.endpoint.deviceId
                        enabled: modelData.available && !root.endpoint.switchingDevice
                        showChevron: false
                        Accessible.description: (selected ? "Current default " : "Make default ") + root.direction
                        ShellToolTip {
                            text: deviceButton.modelData.name
                            visible: deviceButton.labelTruncated && (deviceButton.hovered || deviceButton.visualFocus)
                        }
                        onTriggered: root.endpoint.selectDevice(modelData.id)
                        onActiveFocusChanged: {
                            if (!activeFocus)
                                return;
                            const viewport = deviceScroll.contentItem as Flickable;
                            if (!viewport)
                                return;
                            const top = deviceButton.y;
                            if (top < viewport.contentY)
                                viewport.contentY = top;
                            else if (top + height > viewport.contentY + viewport.height)
                                viewport.contentY = top + height - viewport.height;
                        }
                    }
                }
            }
        }

        MenuBanner {
            id: statusBanner

            Layout.fillWidth: true
            visible: root.endpoint.error.length > 0 || root.endpoint.switchingDevice || (root.devicesExpanded && root.endpoint.devices.length === 0)
            tone: root.endpoint.error.length > 0 ? "error" : "info"
            spinning: root.endpoint.error.length === 0 && (root.endpoint.switchingDevice || root.endpoint.loading)
            text: root.endpoint.error || (root.endpoint.switchingDevice ? "Switching " + root.direction + "..." : root.endpoint.loading ? "Finding devices..." : "No " + root.direction + " devices connected.")
        }

        MenuButton {
            id: dismissErrorButton
            objectName: "volumeDismissErrorButton"
            Layout.fillWidth: true
            visible: root.endpoint.actionError.length > 0
            label: "Dismiss"
            glyph: "\uf00d"
            showChevron: false
            onTriggered: root.endpoint.clearError()
        }
    }
}
