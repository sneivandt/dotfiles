pragma ComponentBehavior: Bound

import QtQuick
import "../components"
import "../lib/Theme.js" as Theme

MenuButton {
    id: root

    required property var accessPoint
    required property bool detailsAvailable
    required property bool working
    property bool showDevice: false

    signal disconnectRequested(var accessPoint)

    label: accessPoint.name
    detail: {
        const parts = [];
        if (accessPoint.profileLabel)
            parts.push(accessPoint.profileLabel);
        if (accessPoint.advanced)
            parts.push("Opens Advanced settings");
        else if (accessPoint.saved && !accessPoint.active && accessPoint.available)
            parts.push("Saved");
        if (showDevice)
            parts.push(accessPoint.device);
        return parts.join(" · ");
    }
    trailing: accessPoint.active ? (detailsAvailable ? "Connected" : "Last known") : accessPoint.available ? accessPoint.signal + "%" : "Saved"
    trailingDetail: !accessPoint.available && !accessPoint.active ? (accessPoint.hidden ? "Hidden" : "Not in range") : ""
    Accessible.description: [detail, trailing, trailingDetail].filter(part => part.length > 0).join(", ")
    glyph: "\uf1eb"
    glyphColor: accessPoint.active ? Theme.blue : (!accessPoint.available ? Theme.muted : (accessPoint.signal >= 70 ? Theme.foreground : (accessPoint.signal >= 40 ? Theme.mutedStrong : Theme.yellow)))
    badgeGlyph: accessPoint.protected || accessPoint.advanced ? "\uf023" : ""
    badgeColor: Theme.mutedStrong
    selected: accessPoint.active
    enabled: detailsAvailable && !working
    clickable: !accessPoint.active
    hoverEnabled: clickable || !!accessPoint.profileLabel
    focusPolicy: hoverEnabled || activeFocus ? Qt.StrongFocus : Qt.NoFocus
    showChevron: !accessPoint.active

    trailingItem: MenuIconButton {
        objectName: "networkDisconnectButton"
        visible: Boolean(root.accessPoint.active && root.accessPoint.device)
        implicitWidth: 28
        implicitHeight: 28
        glyph: "\uf127"
        tooltip: "Disconnect"
        Accessible.name: "Disconnect from " + root.label
        accentColor: Theme.red
        accentBackground: Theme.redSoft
        enabled: root.detailsAvailable && !root.working
        onTriggered: root.disconnectRequested(root.accessPoint)
    }

    ShellToolTip {
        text: root.detail
        visible: !!root.accessPoint.profileLabel && (root.hovered || root.visualFocus)
    }
}
