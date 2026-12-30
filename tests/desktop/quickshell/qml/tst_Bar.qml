import QtQuick
import QtTest
import Quickshell
import Quickshell.Hyprland
import Quickshell.Services.Mpris
import Quickshell.Services.SystemTray
import Quickshell.Services.UPower
import "../../../../symlinks/config/quickshell/bar" as BarModule
import "../../../../symlinks/config/quickshell/components" as Components
import "../../../../symlinks/config/quickshell/lib/Theme.js" as Theme

Item {
    width: 1920
    height: 120

    Component {
        id: audioStubComponent

        QtObject {
            property bool recording: false
            property QtObject microphone: QtObject {
                property bool available: true
                property bool loading: false
                property bool busy: false
                property bool switchingDevice: false
                property string deviceId: "source-1"
                property string deviceName: "Microphone"
                property var devices: []
                property real volume: 0.5
                property bool muted: false
                property string error: ""
                property string actionError: ""
                function refresh() {}
            }
            property bool available: true
            property bool loading: false
            property bool busy: false
            property bool switchingDevice: false
            property string deviceId: "sink-1"
            property string deviceName: "Speakers"
            property var devices: []
            property real volume: 0.5
            property bool muted: false
            property string error: ""
            property string actionError: ""
            property var setVolumeCalls: []
            property int toggleMutedCalls: 0

            function setVolume(value) {
                setVolumeCalls = setVolumeCalls.concat([value]);
                volume = Math.max(0, Math.min(1.5, value));
            }

            function toggleMuted() {
                toggleMutedCalls++;
                muted = !muted;
            }

            function refresh() {
            }
        }
    }

    Component {
        id: networkStubComponent

        QtObject {
            property bool available: true
            property bool detailsAvailable: true
            property bool connected: true
            property string connectionName: "Office Wi-Fi"
            property string connectionType: "wifi"
            property string deviceName: "wlan0"
            property string icon: "\uf1eb"
            property bool wifiEnabled: true
            property bool wifiHardwareEnabled: true
            property bool wifiAvailable: true
            property bool loading: false
            property bool busy: false
            property bool working: false
            property bool scanning: false
            property string operation: ""
            property string actionLabel: ""
            property string actionError: ""
            property string statusError: ""
            property string error: ""
            property var networks: []
            property var connections: []
            property var adapters: []
            property string connectivity: "full"
            property bool menuOpen: false

            signal credentialsRequested(var accessPoint)
        }
    }

    Component {
        id: marketsStubComponent

        QtObject {
            property var quotes: []
            property var missingSymbols: []
            property int updated: 0
            property bool loading: false
            property string error: ""
            property int refreshCalls: 0

            function refresh(force) {
                refreshCalls++;
            }
        }
    }

    Component {
        id: menuControllerStubComponent

        QtObject {
            property var openMenu: null
            property int dismissCalls: 0
            property var toggledMenus: []

            function toggle(menu) {
                toggledMenus = toggledMenus.concat([menu]);
                if (openMenu === menu && menu.visible && !menu.closing) {
                    menu.visible = false;
                    openMenu = null;
                } else {
                    dismiss();
                    openMenu = menu;
                    menu.visible = true;
                }
            }

            function dismiss() {
                dismissCalls++;
                const active = openMenu;
                openMenu = null;
                if (active)
                    active.visible = false;
            }
        }
    }

    Component {
        id: workspaceStubComponent

        QtObject {
            property int id: 1
            property bool active: true
            property bool urgent: false
            property bool hasFullscreen: false
            property var monitor: null
            property QtObject toplevels: QtObject {
                property var values: []
            }
        }
    }

    Component {
        id: monitorStubComponent

        QtObject {
            property int id: 1
            property string name: "DP-1"
            property var activeWorkspace: null
        }
    }

    Component {
        id: playerStubComponent

        QtObject {
            property string dbusName: "org.mpris.MediaPlayer2.mpv"
            property int playbackState: MprisPlaybackState.Playing
            property bool isPlaying: true
            property string trackArtist: "Boards of Canada"
            property string trackTitle: "Roygbiv"
            property bool canTogglePlaying: true
            property bool canGoPrevious: true
            property bool canGoNext: true
            property int toggleCalls: 0
            property int previousCalls: 0
            property int nextCalls: 0

            function togglePlaying() {
                toggleCalls++;
            }

            function previous() {
                previousCalls++;
            }

            function next() {
                nextCalls++;
            }
        }
    }

    Component {
        id: barComponent

        BarModule.Bar {
            player: Mpris.players.values[0] || null
        }
    }

    TestCase {
        name: "Bar"
        when: windowShown

        function initTestCase() {
            verify(Quickshell.testMode === true, "Run with -import tests/qml/mocks; live Quickshell services are forbidden.");
        }

        property var createdBars: []

        function init() {
            createdBars = [];
            Quickshell.reset();
            Hyprland.reset();
            Mpris.reset();
            SystemTray.reset();
            UPower.reset();
        }

        function cleanup() {
            for (let i = 0; i < createdBars.length; i++) {
                if (createdBars[i])
                    createdBars[i].destroy();
            }
            createdBars = [];
            wait(0);
            Quickshell.reset();
            Hyprland.reset();
            Mpris.reset();
            SystemTray.reset();
            UPower.reset();
        }

        function createBar(width, height) {
            const screen = { name: "DP-1", width: width || 1920, height: height || 1080 };
            const ws1 = createTemporaryObject(workspaceStubComponent, parent, { id: 1, active: true });
            const ws2 = createTemporaryObject(workspaceStubComponent, parent, { id: 2, active: false });
            const monitor = createTemporaryObject(monitorStubComponent, parent, { id: 1, name: "DP-1", activeWorkspace: ws1 });
            ws1.monitor = monitor;
            ws2.monitor = monitor;
            Quickshell.screens = [screen];
            Hyprland.monitors = [monitor];
            Hyprland.focusedMonitor = monitor;
            Hyprland.workspaces.values = [ws1, ws2];

            const audio = createTemporaryObject(audioStubComponent, parent);
            const network = createTemporaryObject(networkStubComponent, parent);
            const markets = createTemporaryObject(marketsStubComponent, parent);
            const controller = createTemporaryObject(menuControllerStubComponent, parent);
            const bar = barComponent.createObject(parent, {
                modelData: screen,
                audio: audio,
                network: network,
                markets: markets,
                currentDate: new Date(2026, 3, 18, 9, 5, 0),
                menuController: controller
            });
            verify(bar !== null);
            createdBars.push(bar);
            bar.contentItem.parent = parent;
            return {
                bar: bar,
                audio: audio,
                network: network,
                markets: markets,
                controller: controller,
                monitor: monitor,
                ws1: ws1,
                ws2: ws2
            };
        }

        function test_width_budget_and_media_block_visibility() {
            const player = createTemporaryObject(playerStubComponent, parent);
            Mpris.players.values = [player];

            const ctx = createBar(1920, 1080);
            const bar = ctx.bar;
            const mediaGroup = findChild(bar.contentItem, "barMediaGroup");
            const mediaBlock = findChild(bar.contentItem, "barMediaBlock");
            const clockButton = findChild(bar.contentItem, "barClockButton");
            verify(mediaGroup !== null && mediaBlock !== null && clockButton !== null);

            compare(bar.visible, true);
            compare(mediaGroup.visible, true);
            compare(mediaBlock.prefix, "Boards of Canada");
            compare(mediaBlock.text, "Roygbiv");
            compare(clockButton.text, Qt.formatDate(bar.currentDate, "ddd MMM dd") + " 09:05");

            // Media click actions dismiss menus and invoke player controls.
            mediaBlock.activated(Qt.LeftButton);
            compare(player.toggleCalls, 1);
            mediaBlock.activated(Qt.MiddleButton);
            compare(player.previousCalls, 1);
            mediaBlock.activated(Qt.RightButton);
            compare(player.nextCalls, 1);
            compare(ctx.controller.dismissCalls, 3);

            // Narrow bar so mediaGroup.room falls into icon-only range (44 <= room < 140).
            const baseOverhead = bar.width - mediaGroup.room;
            bar.width = Math.round(baseOverhead + 90);
            compare(mediaGroup.visible, true);
            compare(mediaBlock.text, "");

            // Narrow further so mediaGroup.room < 44 hides mediaGroup and switches clock to compact HH:mm.
            bar.width = Math.round(baseOverhead + 20);
            compare(mediaGroup.visible, false);
            compare(clockButton.text, "09:05");
        }

        function test_open_media_tooltip_wraps_only_long_tracks() {
            const player = createTemporaryObject(playerStubComponent, parent);
            Mpris.players.values = [player];
            const ctx = createBar(1920, 1080);
            const media = findChild(ctx.bar.contentItem, "barMediaBlock");
            const tip = media.data.find(item => item instanceof Components.ShellToolTip);
            tip.delay = 0;
            mouseMove(media, media.width / 2, media.height / 2);
            tryCompare(tip, "opened", true);

            player.trackTitle = "W".repeat(120);
            wait(0);
            verify(tip.opened);
            verify(tip.width <= 460);
            verify(tip.contentItem.lineCount > 2);
            verify(tip.contentItem.paintedWidth <= tip.availableWidth);

            player.trackTitle = "Dayvan Cowboy";
            wait(0);
            verify(tip.opened);
            compare(tip.contentItem.lineCount, 2);
            tip.close();
        }

        function test_fullscreen_and_destruction_dismiss_anchored_open_menu() {
            const ctx = createBar(1280, 720);
            const bar = ctx.bar;
            const volumeMenu = findChild(bar.contentItem, "barVolumeMenu");
            verify(volumeMenu !== null);
            compare(volumeMenu.anchorWindow, bar);

            bar.toggleMenu(volumeMenu);
            compare(ctx.controller.openMenu, volumeMenu);
            compare(volumeMenu.visible, true);

            // Entering fullscreen on this monitor's active workspace dismisses bar-anchored menu.
            const beforeDismiss = ctx.controller.dismissCalls;
            ctx.ws1.hasFullscreen = true;
            compare(ctx.controller.dismissCalls, beforeDismiss + 1);
            compare(ctx.controller.openMenu, null);
            compare(volumeMenu.visible, false);

            // A menu anchored to a different window is not dismissed by this bar.
            ctx.ws1.hasFullscreen = false;
            const foreignMenu = { anchorWindow: {}, visible: true, closing: false };
            ctx.controller.openMenu = foreignMenu;
            const beforeForeign = ctx.controller.dismissCalls;
            ctx.ws1.hasFullscreen = true;
            compare(ctx.controller.dismissCalls, beforeForeign);
            compare(ctx.controller.openMenu, foreignMenu);

            // Destroying the bar dismisses a menu anchored to it.
            ctx.ws1.hasFullscreen = false;
            ctx.controller.openMenu = null;
            const ephemeral = barComponent.createObject(parent, {
                modelData: Quickshell.screens[0],
                audio: ctx.audio,
                network: ctx.network,
                markets: ctx.markets,
                currentDate: new Date(2026, 3, 18, 9, 5, 0),
                menuController: ctx.controller
            });
            verify(ephemeral !== null);
            const ephemeralMenu = findChild(ephemeral.contentItem, "barVolumeMenu");
            verify(ephemeralMenu !== null);
            ephemeral.toggleMenu(ephemeralMenu);
            compare(ctx.controller.openMenu, ephemeralMenu);

            const beforeDestroy = ctx.controller.dismissCalls;
            ephemeral.destroy();
            tryCompare(ctx.controller, "dismissCalls", beforeDestroy + 1);
            compare(ctx.controller.openMenu, null);
        }

        function test_markets_sits_directly_beside_network_and_anchors_its_menu() {
            const ctx = createBar(1280, 720);
            const content = ctx.bar.contentItem;
            const markets = findChild(content, "barStocksButton");
            const network = findChild(content, "barNetworkButton");
            const menu = findChild(content, "barStocksMenu");
            tryVerify(() => markets.width > 0 && markets.mapToItem(network, markets.width, 0).x === 0);
            markets.activated(Qt.LeftButton);
            compare(ctx.controller.openMenu, menu);
            compare(menu.anchorItem, markets);
        }

        function test_audio_network_and_workspace_actions() {
            const ctx = createBar(1280, 720);
            const bar = ctx.bar;
            const volumeButton = findChild(bar.contentItem, "barVolumeButton");
            const volumeMenu = findChild(bar.contentItem, "barVolumeMenu");
            const networkButton = findChild(bar.contentItem, "barNetworkButton");
            const networkMenu = findChild(bar.contentItem, "barNetworkMenu");
            const networkEditor = findChild(bar.contentItem, "barNetworkEditorProcess");
            const workspaceGroup = findChild(bar.contentItem, "barWorkspaceGroup");
            verify(volumeButton !== null && volumeMenu !== null && networkButton !== null && networkMenu !== null && networkEditor !== null && workspaceGroup !== null);

            compare(findChild(bar.contentItem, "barMicrophoneButton"), null);
            compare(volumeButton.text, "");
            compare(volumeButton.tooltip.includes("Microphone muted"), false);
            compare(volumeButton.tooltip.includes("Audio capture active"), false);

            // Mic mute surfaces in the tooltip only; active capture shows red REC on the volume button.
            ctx.audio.microphone.muted = true;
            compare(volumeButton.text, "");
            verify(volumeButton.tooltip.includes("Microphone muted"));
            ctx.audio.recording = true;
            compare(volumeButton.text, "REC");
            compare(volumeButton.labelColor, Qt.color(Theme.red));
            verify(volumeButton.tooltip.includes("Audio capture active"));
            verify(volumeButton.tooltip.includes("Microphone muted"));
            ctx.audio.microphone.muted = false;
            compare(volumeButton.text, "REC");
            compare(volumeButton.tooltip.includes("Microphone muted"), false);
            ctx.audio.recording = false;
            compare(volumeButton.text, "");

            // Volume scroll adjusts by +/- 5%, middle click toggles mute, left click toggles menu.
            volumeButton.scrolled(1);
            volumeButton.scrolled(-2);
            compare(ctx.audio.setVolumeCalls.length, 2);
            fuzzyCompare(ctx.audio.setVolumeCalls[0], 0.55, 0.0001);
            fuzzyCompare(ctx.audio.setVolumeCalls[1], 0.45, 0.0001);

            volumeButton.activated(Qt.MiddleButton);
            compare(ctx.audio.toggleMutedCalls, 1);
            compare(ctx.controller.openMenu, null);

            volumeButton.activated(Qt.LeftButton);
            compare(ctx.controller.openMenu, volumeMenu);
            compare(volumeButton.selected, true);
            volumeMenu.showInput = true;
            compare(volumeButton.selected, true);
            volumeButton.activated(Qt.LeftButton);
            compare(ctx.controller.openMenu, null);

            // Network left click switches to NetworkMenu; right click dismisses and launches nm-connection-editor.
            networkButton.activated(Qt.LeftButton);
            compare(ctx.controller.openMenu, networkMenu);

            networkButton.activated(Qt.RightButton);
            compare(ctx.controller.openMenu, null);
            compare(networkEditor.detachedStarts, 1);

            // Workspace request dismisses any open menu and dispatches Hyprland workspace focus.
            bar.toggleMenu(volumeMenu);
            compare(ctx.controller.openMenu, volumeMenu);
            workspaceGroup.workspaceRequested(3);
            compare(ctx.controller.openMenu, null);
            compare(Hyprland.dispatched, ["hl.dsp.focus({ workspace = 3 })"]);
        }

        function test_volume_tabs_outline_the_active_direction_without_changing_the_bar_marker() {
            const ctx = createBar(1280, 720);
            const bar = ctx.bar;
            const volumeButton = findChild(bar.contentItem, "barVolumeButton");
            const menu = findChild(bar.contentItem, "barVolumeMenu");
            const output = findChild(menu, "volumeOutputButton");
            const input = findChild(menu, "volumeInputButton");
            const deviceToggle = findChild(menu, "volumeDeviceToggle");
            verify(output !== null && input !== null && deviceToggle !== null);
            bar.toggleMenu(menu);
            tryCompare(menu, "reveal", 1);

            compare(output.tab, true);
            compare(input.tab, true);
            compare(output.Accessible.role, Accessible.PageTab);
            compare(input.Accessible.role, Accessible.PageTab);
            compare(output.Accessible.selected, true);
            compare(input.Accessible.selected, false);
            compare(output.centerLabel, true);
            compare(input.centerLabel, true);
            compare(output.background.border.width, 1);
            compare(input.background.border.width, 0);
            compare(findChild(output, "menuSelectionIndicator").visible, false);
            compare(findChild(input, "menuSelectionIndicator").visible, false);
            const barMarker = volumeButton.background.children[0];
            compare(barMarker.y + barMarker.height, volumeButton.background.height);
            compare(barMarker.x + barMarker.width / 2, volumeButton.background.width / 2);
            compare(barMarker.color, Qt.color(Theme.blue));
            compare(barMarker.height, 2);

            input.triggered();
            compare(output.selected, false);
            compare(input.selected, true);
            compare(output.Accessible.selected, false);
            compare(input.Accessible.selected, true);
            compare(output.background.border.width, 0);
            compare(input.background.border.width, 1);
            compare(input.background.border.color, Qt.color(Theme.blue));

            deviceToggle.triggered();
            compare(deviceToggle.selected, true);
            compare(findChild(deviceToggle, "menuSelectionIndicator").visible, false);
            deviceToggle.triggered();
            compare(deviceToggle.selected, false);
        }
    }
}
