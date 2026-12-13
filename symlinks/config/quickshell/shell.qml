//@ pragma UseQApplication
pragma ComponentBehavior: Bound

import QtQml
import Quickshell
import Quickshell.Io
import Quickshell.Services.Mpris
import "lib/MediaPlayer.js" as MediaPlayer
import "bar"
import "components"
import "menus"
import "overlays"
import "state"

ShellRoot {
    id: shell
    property ShellPopup openMenu: null
    readonly property var player: MediaPlayer.select(Mpris.players, MprisPlaybackState.Playing, MprisPlaybackState.Paused)

    function toggle(menu) {
        if (menu.visible && !menu.closing) {
            menu.close();
        } else {
            dismiss();
            openMenu = menu;
            menu.visible = true;
        }
    }

    function dismiss() {
        const active = openMenu;
        openMenu = null;
        if (active)
            active.visible = false;
    }

    Connections {
        target: shell.openMenu

        function onVisibleChanged() {
            if (shell.openMenu && !shell.openMenu.visible)
                shell.openMenu = null;
        }
    }

    AudioState {
        id: audioState
        objectName: "shellAudioState"
    }
    NetworkState {
        id: networkState
        objectName: "shellNetworkState"
        menuOpen: shell.openMenu instanceof NetworkMenu && shell.openMenu.visible
    }
    MarketState {
        id: marketState
        objectName: "shellMarketState"
        menuOpen: shell.openMenu instanceof StocksMenu && shell.openMenu.visible
    }
    SystemClock {
        id: clock
        precision: SystemClock.Minutes
    }
    ReloadNotice {
        id: reloadNotice
        objectName: "shellReloadNotice"
    }
    Osd {
        id: osd
        objectName: "shellOsd"
        audio: audioState
        suppressAudio: shell.openMenu instanceof VolumeMenu && shell.openMenu.visible
    }
    IpcHandler {
        objectName: "shellMediaIpc"
        target: "media"
        function control(action: string): void {
            MediaPlayer.control(shell.player, action);
        }
    }
    IpcHandler {
        objectName: "shellOsdIpc"
        target: "osd"
        function display(kind: string, percent: string, muted: string): void {
            osd.show(kind, percent, muted);
        }
    }

    Connections {
        target: Quickshell

        function onReloadCompleted() {
            Quickshell.inhibitReloadPopup();
            reloadNotice.showResult("");
        }

        function onReloadFailed(errorString) {
            Quickshell.inhibitReloadPopup();
            reloadNotice.showResult(errorString);
        }
    }

    Variants {
        objectName: "shellBars"
        model: Quickshell.screens

        Bar {
            player: shell.player
            audio: audioState
            network: networkState
            markets: marketState
            currentDate: clock.date
            menuController: shell
        }
    }
}
