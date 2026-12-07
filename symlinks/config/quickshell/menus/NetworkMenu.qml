pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import "../components"
import "../lib/Theme.js" as Theme

ShellPopup {
    id: root

    required property var network
    property var selectedNetwork: null
    property alias passwordVisible: credentialsForm.passwordVisible
    readonly property bool enteringCredentials: selectedNetwork !== null
    readonly property var extraConnections: root.network.connections.filter(connection => {
        return connection.type !== "wifi" || root.enteringCredentials || !root.network.wifiEnabled || !root.network.networks.some(accessPoint => {
            return accessPoint.active && accessPoint.uuid === connection.uuid && accessPoint.device === connection.device;
        });
    })

    signal openEditorRequested

    dismissOnEscape: !enteringCredentials

    function clearCredentials() {
        credentialsForm.clear();
        selectedNetwork = null;
    }

    function editAdvanced() {
        clearCredentials();
        close();
        openEditorRequested();
    }

    function requestCredentials(accessPoint) {
        clearCredentials();
        selectedNetwork = accessPoint;
        Qt.callLater(() => {
            if (!root || !root.visible || root.closing || root.selectedNetwork !== accessPoint)
                return;
            credentialsForm.focusInitialField();
        });
    }

    function selectNetwork(accessPoint) {
        if (accessPoint.active)
            return;

        if (accessPoint.advanced)
            editAdvanced();
        else if (accessPoint.requiresSsid || (accessPoint.protected && !accessPoint.saved))
            requestCredentials(accessPoint);
        else
            network.connectNetwork(accessPoint, "", "");
    }

    function submitCredentials() {
        credentialsForm.submit();
    }

    onEscapePressed: clearCredentials()
    onVisibleChanged: clearCredentials()
    onClosingChanged: {
        if (closing)
            clearCredentials();
    }

    Connections {
        function onCredentialsRequested(accessPoint) {
            if (root.visible && !root.closing)
                root.requestCredentials(accessPoint);
        }

        target: root.network
    }

    ColumnLayout {
        width: parent.width
        spacing: Theme.spacing

        MenuHeader {
            id: header

            Layout.fillWidth: true
            title: "Network"
            subtitle: !root.network.detailsAvailable ? (root.network.loading ? "Checking connection…" : "Status unavailable") : root.network.connected ? (root.network.connectivity === "portal" ? "Sign in to this network" : root.network.connectivity === "limited" ? "Limited internet" : "Connected") : "No active connection"
            icon: root.network.icon
            accentColor: Theme.blue
            accentBackground: Theme.blueSoft
            trailingItem: MenuIconButton {
                glyph: "\uf021"
                tooltip: root.network.wifiAvailable && root.network.wifiEnabled ? "Rescan Wi-Fi networks" : "Refresh network status"
                enabled: !root.network.working && !root.network.loading
                spinning: root.network.scanning || root.network.loading
                onTriggered: root.network.rescan()
            }
        }

        ScrollView {
            id: scroll

            Layout.fillWidth: true
            Layout.minimumHeight: 0
            Layout.preferredHeight: Math.min(body.implicitHeight, Layout.maximumHeight)
            Layout.maximumHeight: Math.min(440, Math.max(0, root.availableContentHeight - header.implicitHeight - advanced.implicitHeight - Theme.spacing * 2))
            contentWidth: availableWidth
            contentHeight: body.implicitHeight
            clip: true
            ScrollBar.horizontal.policy: ScrollBar.AlwaysOff
            ScrollBar.vertical: ShellScrollBar {}

            ColumnLayout {
                id: body

                width: scroll.availableWidth
                spacing: Theme.spacing

                MenuSectionLabel {
                    Layout.fillWidth: true
                    visible: root.extraConnections.length > 0
                    text: "Active"
                }

                Repeater {
                    model: root.extraConnections

                    delegate: MenuButton {
                        required property var modelData

                        Layout.fillWidth: true
                        glyph: modelData.type === "wifi" ? "\uf1eb" : "\uf6ff"
                        label: modelData.name
                        trailing: root.network.detailsAvailable ? "Connected" : "Last known"
                        clickable: false
                        showChevron: false
                    }
                }

                MenuButton {
                    Layout.fillWidth: true
                    visible: root.network.wifiAvailable
                    glyph: "\uf1eb"
                    label: "Wi-Fi"
                    detail: !root.network.wifiHardwareEnabled ? "Blocked by hardware or airplane mode" : root.network.adapters.filter(adapter => {
                        return adapter.managed;
                    }).length === 0 ? "Adapters are unmanaged · use Advanced" : ""
                    selected: root.network.wifiEnabled
                    showSelectionIndicator: false
                    enabled: root.network.detailsAvailable && root.network.wifiAvailable && !root.network.working
                    showChevron: false
                    Accessible.role: Accessible.CheckBox
                    Accessible.checked: root.network.wifiEnabled
                    onTriggered: {
                        root.clearCredentials();
                        root.network.setWifiEnabled(!root.network.wifiEnabled);
                    }

                    trailingItem: MenuSwitch {
                        checked: root.network.wifiEnabled
                        enabled: root.network.detailsAvailable && root.network.wifiAvailable && !root.network.working
                    }
                }

                MenuBanner {
                    Layout.fillWidth: true
                    visible: root.network.working || (root.network.loading && !root.network.detailsAvailable)
                    tone: "info"
                    spinning: true
                    labelObjectName: "networkActionLabel"
                    text: root.network.actionLabel || "Refreshing network status…"
                }

                MenuBanner {
                    Layout.fillWidth: true
                    visible: root.network.error.length > 0
                    tone: "error"
                    labelObjectName: "networkError"
                    text: root.network.error
                }

                MenuSectionLabel {
                    Layout.fillWidth: true
                    visible: !root.enteringCredentials && root.network.wifiAvailable && root.network.wifiEnabled
                    text: "Wi-Fi networks"
                }

                Text {
                    Layout.fillWidth: true
                    visible: !root.enteringCredentials && root.network.detailsAvailable && root.network.wifiAvailable && root.network.wifiEnabled && root.network.networks.length === 0
                    text: root.network.scanning ? "Looking for networks..." : "No networks found. Use Rescan to search."
                    font.family: Theme.font
                    font.pixelSize: Theme.textSmall
                    color: Theme.mutedStrong
                    wrapMode: Text.Wrap
                }

                Repeater {
                    objectName: "networkChoices"
                    model: !root.enteringCredentials && root.network.wifiEnabled ? root.network.networks : []

                    delegate: NetworkRow {
                        id: networkButton

                        required property var modelData

                        Layout.fillWidth: true
                        accessPoint: modelData
                        detailsAvailable: root.network.detailsAvailable
                        working: root.network.working
                        showDevice: root.network.adapters.length > 1
                        onTriggered: root.selectNetwork(modelData)
                        onDisconnectRequested: accessPoint => root.network.disconnectNetwork(accessPoint)
                        onActiveFocusChanged: {
                            if (!activeFocus)
                                return;
                            const viewport = scroll.contentItem as Flickable;
                            if (!viewport)
                                return;
                            if (networkButton.y < viewport.contentY)
                                viewport.contentY = networkButton.y;
                            else if (networkButton.y + height > viewport.contentY + viewport.height)
                                viewport.contentY = networkButton.y + height - viewport.height;
                        }
                    }
                }

                NetworkCredentialsForm {
                    id: credentialsForm

                    Layout.fillWidth: true
                    visible: root.enteringCredentials
                    selectedNetwork: root.selectedNetwork
                    canSubmit: root.network.detailsAvailable && root.network.wifiEnabled && !root.network.working
                    onCancelled: root.clearCredentials()
                    onSubmitted: (password, ssid) => {
                        const accessPoint = root.selectedNetwork;
                        root.clearCredentials();
                        if (accessPoint)
                            root.network.connectNetwork(accessPoint, password, ssid);
                    }
                }
            }
        }

        MenuButton {
            id: advanced

            Layout.fillWidth: true
            glyph: "\uf1de"
            label: "Advanced settings"
            onTriggered: root.editAdvanced()
        }
    }
}
