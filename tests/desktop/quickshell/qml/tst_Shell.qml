import QtQuick
import QtTest
import Quickshell
import Quickshell.Hyprland
import Quickshell.Services.Mpris
import Quickshell.Services.Pipewire
import Quickshell.Services.SystemTray
import Quickshell.Services.UPower

Item {
    width: 1280
    height: 720

    TestCase {
        name: "Shell"
        when: windowShown

        function initTestCase() {
            verify(Quickshell.testMode === true, "Run with -import tests/qml/mocks; live Quickshell services are forbidden.");
        }

        function init() {
            Quickshell.reset();
            Hyprland.reset();
            Mpris.reset();
            SystemTray.reset();
            UPower.reset();
            Pipewire.ready = false;
            Pipewire.defaultAudioSink = null;
            Pipewire.preferredDefaultAudioSink = null;
            Pipewire.nodes.values = [];
        }

        function cleanup() {
            Quickshell.reset();
            Hyprland.reset();
            Mpris.reset();
            SystemTray.reset();
            UPower.reset();
        }

        function createShell() {
            const url = Qt.resolvedUrl("../../../../symlinks/config/quickshell/shell.qml");
            const component = Qt.createComponent(url);
            compare(component.status, Component.Ready, component.errorString());
            const shell = createTemporaryObject(component, parent);
            verify(shell !== null);
            return shell;
        }

        function test_hardware_controls_follow_the_bar_and_respect_player_capabilities() {
            Quickshell.screens = [{ name: "DP-1", width: 1280, height: 720 }];
            const shell = createShell();
            const handler = findChild(shell, "shellMediaIpc");
            const bar = findChild(shell, "shellBars").instances[0];
            compare(handler.target, "media");
            handler.control("next");

            let browserCalls = 0;
            let spotifyCalls = 0;
            const browser = {
                dbusName: "browser", playbackState: MprisPlaybackState.Playing,
                canTogglePlaying: true, togglePlaying: () => browserCalls++
            };
            const spotify = {
                dbusName: "spotify", playbackState: MprisPlaybackState.Paused,
                canGoNext: true, next: () => spotifyCalls++
            };
            Mpris.players.values = [spotify, browser];
            compare(bar.player, browser);
            handler.control("play-pause");
            handler.control("next");
            compare(browserCalls, 1);
            compare(spotifyCalls, 0);
            spotify.playbackState = MprisPlaybackState.Playing;
            Mpris.players.values = [browser, spotify];
            compare(bar.player, spotify);
            handler.control("next");
            compare(spotifyCalls, 1);
        }

        function test_popup_lifecycle_state_propagation_and_audio_osd_suppression() {
            const screen = { name: "DP-1", width: 1280, height: 720 };
            Quickshell.screens = [screen];
            Hyprland.focusedMonitor = { name: "DP-1" };

            const shell = createShell();
            const networkState = findChild(shell, "shellNetworkState");
            const marketState = findChild(shell, "shellMarketState");
            const osd = findChild(shell, "shellOsd");
            const bars = findChild(shell, "shellBars");
            verify(networkState !== null && marketState !== null && osd !== null && bars !== null);
            compare(bars.instances.length, 1);

            const bar = bars.instances[0];
            bar.contentItem.parent = parent;
            const networkMenu = findChild(bar.contentItem, "barNetworkMenu");
            const stocksMenu = findChild(bar.contentItem, "barStocksMenu");
            const volumeMenu = findChild(bar.contentItem, "barVolumeMenu");
            verify(networkMenu !== null && stocksMenu !== null && volumeMenu !== null);

            // Initially idle: no menu open, on-demand detail pollers stay idle, audio OSD unsuppressed.
            compare(shell.openMenu, null);
            compare(networkState.menuOpen, false);
            compare(marketState.menuOpen, false);
            compare(osd.suppressAudio, false);

            // Opening NetworkMenu propagates menuOpen only to NetworkState.
            shell.toggle(networkMenu);
            compare(shell.openMenu, networkMenu);
            compare(networkMenu.visible, true);
            compare(networkState.menuOpen, true);
            compare(marketState.menuOpen, false);
            compare(osd.suppressAudio, false);

            // Switching directly to StocksMenu dismisses NetworkMenu and activates MarketState.
            shell.toggle(stocksMenu);
            compare(networkMenu.visible, false);
            compare(shell.openMenu, stocksMenu);
            compare(stocksMenu.visible, true);
            compare(networkState.menuOpen, false);
            compare(marketState.menuOpen, true);
            compare(osd.suppressAudio, false);

            // Switching to VolumeMenu suppresses audio OSD while visible.
            shell.toggle(volumeMenu);
            compare(stocksMenu.visible, false);
            compare(shell.openMenu, volumeMenu);
            compare(volumeMenu.visible, true);
            compare(marketState.menuOpen, false);
            compare(osd.suppressAudio, true);

            // Toggling the already-open VolumeMenu closes it smoothly and clears openMenu once hidden.
            shell.toggle(volumeMenu);
            compare(volumeMenu.closing, true);
            tryCompare(volumeMenu, "visible", false);
            compare(shell.openMenu, null);
            compare(osd.suppressAudio, false);

            // Explicit dismiss() hides immediately.
            shell.toggle(networkMenu);
            compare(networkState.menuOpen, true);
            shell.dismiss();
            compare(shell.openMenu, null);
            compare(networkMenu.visible, false);
            compare(networkState.menuOpen, false);
        }

        function test_ipc_osd_display_and_reload_signals() {
            const screen = { name: "DP-1", width: 1280, height: 720 };
            Quickshell.screens = [screen];
            Hyprland.focusedMonitor = { name: "DP-1" };

            const shell = createShell();
            const osd = findChild(shell, "shellOsd");
            const osdContent = findChild(osd.contentItem, "osdContent");
            const osdIpc = findChild(shell, "shellOsdIpc");
            const reloadNotice = findChild(shell, "shellReloadNotice");
            verify(osd !== null && osdContent !== null && osdIpc !== null && reloadNotice !== null);
            osd.contentItem.parent = parent;
            reloadNotice.contentItem.parent = parent;

            compare(osdIpc.target, "osd");
            osdIpc.display("brightness", "72", "0");
            compare(osd.visible, true);
            compare(osdContent.kind, "brightness");
            compare(osdContent.percent, 72);
            compare(osdContent.muted, false);

            // Reload completion suppresses Quickshell's default popup and shows success notice.
            Quickshell.reloadCompleted();
            compare(Quickshell.inhibitReloadPopupCalls, 1);
            compare(reloadNotice.visible, true);
            compare(reloadNotice.hasError, false);

            // Reload failure suppresses Quickshell's default popup and surfaces the error message.
            Quickshell.reloadFailed("shell.qml:99: unexpected token");
            compare(Quickshell.inhibitReloadPopupCalls, 2);
            compare(reloadNotice.visible, true);
            compare(reloadNotice.hasError, true);
            compare(reloadNotice.errorMessage, "shell.qml:99: unexpected token");
        }
    }
}
