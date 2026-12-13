pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import Quickshell.Services.SystemTray
import Quickshell.Services.UPower
import Quickshell.Wayland
import "../menus"
import "../lib/Battery.js" as Battery
import "../lib/MediaPlayer.js" as MediaPlayer
import "../lib/Theme.js" as Theme

PanelWindow {
    id: bar
    required property var modelData
    required property var audio
    required property var network
    required property var markets
    required property date currentDate
    required property var menuController
    readonly property var hyprMonitor: Hyprland.monitorFor(screen)
    readonly property var activeWorkspace: hyprMonitor ? hyprMonitor.activeWorkspace : null
    readonly property bool hasFullscreen: Boolean(activeWorkspace && activeWorkspace.hasFullscreen)
    required property var player
    readonly property string track: player ? (player.trackArtist ? player.trackArtist + " - " : "") + (player.trackTitle || "Unknown track") : ""
    readonly property var battery: UPower.displayDevice
    readonly property bool hasBattery: battery && battery.ready && battery.isLaptopBattery
    readonly property real charge: hasBattery ? battery.percentage : 0
    readonly property bool charging: hasBattery && battery.state === UPowerDeviceState.Charging
    readonly property bool fullyCharged: hasBattery && battery.state === UPowerDeviceState.FullyCharged
    readonly property string batteryIcon: Battery.icon(hasBattery, charging, fullyCharged, charge)

    function toggleMenu(menu) {
        menuController.toggle(menu);
    }

    function toggleAudio(input) {
        if (!volumeMenu.visible || volumeMenu.closing || volumeMenu.showInput === input)
            toggleMenu(volumeMenu);
        volumeMenu.showInput = input;
    }

    screen: modelData
    visible: false
    implicitHeight: Theme.barHeight
    exclusiveZone: Theme.barHeight
    color: "transparent"
    // Reserve tiled space, but let floating, dragged, and fullscreen windows cover the bar.
    Component.onCompleted: {
        if (bar.WlrLayershell) {
            bar.WlrLayershell.layer = WlrLayer.Bottom;
            bar.WlrLayershell.namespace = "dotfiles-bar";
        }
        visible = true;
    }
    onHasFullscreenChanged: {
        if (hasFullscreen && menuController.openMenu && menuController.openMenu.anchorWindow === bar)
            menuController.dismiss();
    }
    Component.onDestruction: {
        if (menuController.openMenu && menuController.openMenu.anchorWindow === bar)
            menuController.dismiss();
    }
    anchors {
        top: true
        left: true
        right: true
    }

    RowLayout {
        id: barLayout
        anchors.fill: parent
        anchors.topMargin: Theme.barTopMargin
        anchors.bottomMargin: Theme.barBottomMargin
        anchors.leftMargin: Theme.windowGap
        anchors.rightMargin: Theme.windowGap
        spacing: Theme.spacing

        WorkspaceGroup {
            id: workspaceGroup
            objectName: "barWorkspaceGroup"
            workspaces: Hyprland.workspaces.values
            activeWorkspace: bar.activeWorkspace
            activeToplevel: Hyprland.activeToplevel
            maximumWorkspaceWidth: Math.max(68, bar.width - controls.implicitWidth - clockGroup.implicitWidth - Math.min(112, trayGroup.naturalWidth) - 48)
            titleWidthBudget: Math.max(0, bar.width - controls.implicitWidth - clockGroup.implicitWidth - workspaceWidth - trayGroup.implicitWidth - 160)
            onWorkspaceRequested: number => {
                bar.menuController.dismiss();
                Hyprland.dispatch("hl.dsp.focus({ workspace = " + number + " })");
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            TapHandler {
                onTapped: bar.menuController.dismiss()
            }
        }

        BarGroup {
            id: mediaGroup
            objectName: "barMediaGroup"
            readonly property real room: bar.width - workspaceGroup.width - controls.implicitWidth - clockGroup.implicitWidth - trayGroup.implicitWidth - 64
            visible: bar.player !== null && room >= 44
            Layout.preferredWidth: Math.max(36, Math.min(mediaBlock.implicitWidth, 340, room))
            BarBlock {
                id: mediaBlock
                objectName: "barMediaBlock"
                anchors.fill: parent
                glyph: bar.player && bar.player.isPlaying ? "\uf001" : "\uf04c"
                text: mediaGroup.room >= 140 ? bar.track : ""
                textColor: bar.player && bar.player.isPlaying ? Theme.purple : Theme.mutedStrong
                tooltip: bar.track + "\nClick: play/pause | Middle: previous | Right: next"
                onActivated: button => {
                    bar.menuController.dismiss();
                    if (button === Qt.MiddleButton)
                        MediaPlayer.control(bar.player, "previous");
                    else if (button === Qt.RightButton)
                        MediaPlayer.control(bar.player, "next");
                    else if (button === Qt.LeftButton)
                        MediaPlayer.control(bar.player, "play-pause");
                }
            }
        }

        TrayGroup {
            id: trayGroup
            objectName: "barTrayGroup"
            maximumWidth: Math.max(68, bar.width - controls.implicitWidth - clockGroup.implicitWidth - workspaceGroup.workspaceWidth - 48)
            items: SystemTray.items.values
            anchorWindow: bar
            menuController: bar.menuController
        }

        BarGroup {
            id: controls
            implicitWidth: controlRow.implicitWidth
            Row {
                id: controlRow
                BarBlock {
                    id: stocksButton
                    objectName: "barStocksButton"
                    glyph: "\uf201"
                    tooltip: "Markets"
                    selected: stocksMenu.visible && !stocksMenu.closing
                    onActivated: bar.toggleMenu(stocksMenu)
                }
                BarBlock {
                    id: networkButton
                    objectName: "barNetworkButton"
                    glyph: bar.network.icon
                    tooltip: !bar.network.available ? "Network status unavailable" : (bar.network.connected ? (bar.network.connectionName || "Connected") : "Network")
                    textColor: !bar.network.available ? Theme.yellow : (bar.network.connected ? Theme.foreground : Theme.mutedStrong)
                    selected: networkMenu.visible && !networkMenu.closing
                    onActivated: button => {
                        if (button === Qt.RightButton) {
                            bar.menuController.dismiss();
                            networkEditor.startDetached();
                        } else {
                            bar.toggleMenu(networkMenu);
                        }
                    }
                }
                BarBlock {
                    objectName: "barMicrophoneButton"
                    visible: bar.audio.microphone.muted || bar.audio.recording
                    glyph: bar.audio.microphone.muted ? "\uf131" : "\uf130"
                    text: bar.audio.recording ? "REC" : ""
                    textColor: bar.audio.recording ? Theme.red : Theme.yellow
                    tooltip: (bar.audio.microphone.muted ? "Default microphone muted" : "Microphone") + (bar.audio.recording ? "\nAudio capture active" : "")
                    selected: volumeMenu.visible && volumeMenu.showInput && !volumeMenu.closing
                    onActivated: bar.toggleAudio(true)
                }
                BarBlock {
                    id: volumeButton
                    objectName: "barVolumeButton"
                    glyph: bar.audio.muted ? "\uf6a9" : "\uf028"
                    tooltip: bar.audio.available ? (bar.audio.muted ? "Muted" : "Volume " + Math.round(bar.audio.volume * 100) + "%") + "\nScroll: volume | Middle click: mute" : "No audio output"
                    textColor: bar.audio.available && !bar.audio.muted ? Theme.foreground : Theme.mutedStrong
                    selected: volumeMenu.visible && !volumeMenu.showInput && !volumeMenu.closing
                    onActivated: button => {
                        if (button === Qt.MiddleButton)
                            bar.audio.toggleMuted();
                        else
                            bar.toggleAudio(false);
                    }
                    onScrolled: steps => bar.audio.setVolume(bar.audio.volume + steps * 0.05)
                }
                BarBlock {
                    id: powerButton
                    objectName: "barPowerButton"
                    glyph: "\uf011"
                    tooltip: "Power and session"
                    selected: powerMenu.visible && !powerMenu.closing
                    onActivated: bar.toggleMenu(powerMenu)
                }
                BarBlock {
                    id: batteryButton
                    objectName: "barBatteryButton"
                    visible: bar.hasBattery
                    glyph: bar.batteryIcon
                    tooltip: Math.round(bar.charge * 100) + "% battery" + (bar.charging ? " - Charging" : (bar.fullyCharged ? " - Fully charged" : ""))
                    textColor: bar.charging || bar.fullyCharged ? Theme.green : (bar.charge <= 0.15 ? Theme.red : (bar.charge <= 0.3 ? Theme.yellow : Theme.foreground))
                    selected: batteryMenu.visible && !batteryMenu.closing
                    onActivated: bar.toggleMenu(batteryMenu)
                }
            }
        }

        BarGroup {
            id: clockGroup
            implicitWidth: clockButton.implicitWidth
            BarBlock {
                id: clockButton
                objectName: "barClockButton"
                text: Qt.formatDateTime(bar.currentDate, bar.width < 800 ? "HH:mm" : "ddd MMM dd  HH:mm")
                tooltip: Qt.formatDate(bar.currentDate, "dddd, MMMM d")
                selected: calendarMenu.visible && !calendarMenu.closing
                onActivated: bar.toggleMenu(calendarMenu)
            }
        }
    }

    VolumeMenu {
        id: volumeMenu
        objectName: "barVolumeMenu"
        anchorItem: volumeButton
        explicitAnchorWindow: bar
        audio: bar.audio
    }
    BatteryMenu {
        id: batteryMenu
        objectName: "barBatteryMenu"
        anchorItem: batteryButton
        explicitAnchorWindow: bar
        battery: bar.battery
        devices: UPower.devices.values
    }
    StocksMenu {
        id: stocksMenu
        objectName: "barStocksMenu"
        anchorItem: stocksButton
        explicitAnchorWindow: bar
        quotes: bar.markets.quotes
        missingSymbols: bar.markets.missingSymbols
        updated: bar.markets.updated
        currentDate: bar.currentDate
        loading: bar.markets.loading
        error: bar.markets.error
        onRefreshRequested: bar.markets.refresh(true)
    }
    NetworkMenu {
        id: networkMenu
        objectName: "barNetworkMenu"
        anchorItem: networkButton
        explicitAnchorWindow: bar
        network: bar.network
        onOpenEditorRequested: {
            bar.menuController.dismiss();
            networkEditor.startDetached();
        }
    }
    PowerMenu {
        id: powerMenu
        objectName: "barPowerMenu"
        anchorItem: powerButton
        explicitAnchorWindow: bar
    }
    CalendarMenu {
        id: calendarMenu
        objectName: "barCalendarMenu"
        anchorItem: clockButton
        explicitAnchorWindow: bar
        currentDate: bar.currentDate
    }
    Process {
        id: networkEditor
        objectName: "barNetworkEditorProcess"
        command: ["sh", "-c", "if command -v uwsm >/dev/null 2>&1 && uwsm check is-active >/dev/null 2>&1; then exec uwsm app -t service -- nm-connection-editor; fi; exec nm-connection-editor"]
    }
}
