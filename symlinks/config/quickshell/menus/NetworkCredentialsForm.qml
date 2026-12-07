pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../components"
import "../lib/Theme.js" as Theme

Rectangle {
    id: root

    property var selectedNetwork: null
    property bool canSubmit: false
    property bool passwordVisible: false

    signal cancelled
    signal submitted(string password, string ssid)

    function clear() {
        passwordField.text = "";
        ssidField.text = "";
        passwordVisible = false;
    }

    function focusInitialField() {
        if (!selectedNetwork)
            return;
        if (selectedNetwork.requiresSsid)
            ssidField.forceActiveFocus();
        else
            passwordField.forceActiveFocus();
    }

    function submit() {
        if (!selectedNetwork || !canSubmit)
            return;
        const password = passwordField.text;
        const ssid = ssidField.text;
        clear();
        submitted(password, ssid);
    }

    implicitHeight: credentialsColumn.implicitHeight + 24
    radius: Theme.itemRadius
    color: Theme.raised
    border.width: 1
    border.color: Theme.borderSubtle

    ColumnLayout {
        id: credentialsColumn

        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        spacing: Theme.spacing

        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spacing

            MenuIconButton {
                objectName: "networkCredentialsBack"
                implicitWidth: 28
                implicitHeight: 28
                glyph: "\uf104"
                tooltip: "Back to networks"
                onTriggered: root.cancelled()
            }

            Text {
                objectName: "networkCredentialsTitle"
                Layout.fillWidth: true
                text: root.selectedNetwork ? "Connect to " + root.selectedNetwork.name : ""
                textFormat: Text.PlainText
                font.family: Theme.font
                font.pixelSize: Theme.textBody
                font.weight: Font.DemiBold
                color: Theme.foreground
                wrapMode: Text.Wrap
            }
        }

        Label {
            visible: ssidField.visible
            text: "Hidden network name (SSID)"
            font.family: Theme.font
            font.pixelSize: Theme.textSmall
            color: Theme.mutedStrong
        }

        TextField {
            id: ssidField
            objectName: "networkSsidField"

            Layout.fillWidth: true
            visible: root.selectedNetwork !== null && Boolean(root.selectedNetwork.requiresSsid)
            font.family: Theme.font
            font.pixelSize: Theme.textBody
            color: Theme.foreground
            selectionColor: Theme.selected
            selectedTextColor: Theme.foreground
            placeholderText: "Exact network name"
            placeholderTextColor: Theme.mutedStrong
            padding: 10
            Accessible.name: "Hidden network name, SSID"
            onAccepted: {
                if (passwordField.visible)
                    passwordField.forceActiveFocus();
                else if (connectButton.enabled)
                    root.submit();
            }

            background: Rectangle {
                color: Theme.menuBackground
                radius: Theme.controlRadius
                border.color: ssidField.activeFocus ? Theme.blue : Theme.border
            }
        }

        Label {
            visible: passwordField.visible
            text: "Wi-Fi password"
            font.family: Theme.font
            font.pixelSize: Theme.textSmall
            color: Theme.mutedStrong
        }

        TextField {
            id: passwordField
            objectName: "networkPasswordField"

            Layout.fillWidth: true
            visible: root.selectedNetwork !== null && root.selectedNetwork.protected
            font.family: Theme.font
            font.pixelSize: Theme.textBody
            color: Theme.foreground
            selectionColor: Theme.selected
            selectedTextColor: Theme.foreground
            echoMode: root.passwordVisible ? TextInput.Normal : TextInput.Password
            inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
            placeholderText: "Password"
            placeholderTextColor: Theme.mutedStrong
            padding: 10
            rightPadding: 38
            Accessible.name: "Wi-Fi password"
            onAccepted: {
                if (connectButton.enabled)
                    root.submit();
            }

            background: Rectangle {
                color: Theme.menuBackground
                radius: Theme.controlRadius
                border.color: passwordField.activeFocus ? Theme.blue : Theme.border
            }

            MenuIconButton {
                objectName: "networkRevealPassword"
                anchors.right: parent.right
                anchors.rightMargin: 4
                anchors.verticalCenter: parent.verticalCenter
                implicitWidth: 28
                implicitHeight: 28
                glyph: root.passwordVisible ? "\uf070" : "\uf06e"
                tooltip: root.passwordVisible ? "Hide password" : "Show password"
                selected: root.passwordVisible
                onTriggered: root.passwordVisible = !root.passwordVisible
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: 2
            spacing: Theme.spacing

            MenuButton {
                Layout.fillWidth: true
                implicitHeight: 40
                label: "Cancel"
                centerLabel: true
                showChevron: false
                onTriggered: root.cancelled()
            }

            MenuButton {
                id: connectButton

                Layout.fillWidth: true
                implicitHeight: 40
                label: "Connect"
                selected: true
                centerLabel: true
                showSelectionIndicator: false
                showChevron: false
                enabled: root.canSubmit && (!ssidField.visible || ssidField.text.length > 0) && (!passwordField.visible || passwordField.text.length > 0)
                onTriggered: root.submit()
            }
        }
    }
}
