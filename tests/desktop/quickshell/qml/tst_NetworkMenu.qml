import QtQuick
import QtTest
import Quickshell
import "../../../../symlinks/config/quickshell/menus" as Menus
import "../../../../symlinks/config/quickshell/components" as Components
import "../../../../symlinks/config/quickshell/lib/Theme.js" as Theme

Item {
    width: 500
    height: 700

    Component {
        id: menuComponent

        Menus.NetworkMenu {
            anchorItem: null
            network: QtObject {
                property bool detailsAvailable: true
                property bool loading: false
                property bool connected: true
                property string connectivity: "full"
                property string icon: ""
                property bool wifiAvailable: true
                property bool wifiEnabled: true
                property bool wifiHardwareEnabled: true
                property var adapters: []
                property var connections: []
                property var networks: []
                property bool working: false
                property bool scanning: false
                property string actionLabel: ""
                property string error: ""
                property string requestedUuid: ""
                property string requestedSsid: ""
                property string disconnectedDevice: ""

                signal credentialsRequested(var accessPoint)
                function connectNetwork(accessPoint, password, ssid) {
                    requestedUuid = accessPoint.uuid || "";
                    requestedSsid = ssid || "";
                }
                function disconnectNetwork(accessPoint) { disconnectedDevice = accessPoint.device; }
            }
        }
    }

    TestCase {
        name: "NetworkMenu"
        when: windowShown

        function initTestCase() {
            verify(Quickshell.testMode === true, "Run with -import tests/qml/mocks; live Quickshell services are forbidden.");
        }

        function test_filter_preserves_active_connection_and_resets_on_close() {
            const menu = createTemporaryObject(menuComponent, parent);
            const points = [{name: "Home", active: true, saved: true, available: true},
                            {name: "Home", active: false, saved: true, available: true, profileLabel: "Office", signal: 72}];
            for (let i = 0; i < 12; ++i)
                points.push({name: "Cafe " + i, active: false, saved: false, available: true, signal: 60});
            menu.network.networks = points;
            menu.visible = true;
            tryCompare(menu, "reveal", 1);
            const active = findChild(menu, "activeNetworks").itemAt(0);
            const search = findChild(menu, "networkSearch");
            const saved = findChild(menu, "savedNetworks");
            const nearby = findChild(menu, "nearbyNetworks");
            const viewport = findChild(menu, "networkScroll").contentItem;
            verify(search.visible);
            const top = active.mapToItem(null, 0, 0).y;
            viewport.contentY = 120;
            compare(active.mapToItem(null, 0, 0).y, top);
            search.text = "OFFICE";
            compare(viewport.contentY, 0);
            compare(saved.count, 1);
            compare(nearby.count, 0);
            search.text = "cafe 5";
            compare(saved.count, 0);
            compare(nearby.count, 1);
            compare(active.label, "Home");
            menu.visible = false;
            compare(search.text, "");
            compare(nearby.count, 12);
        }

        function test_profile_detail_identifies_the_clicked_choice() {
            const menu = createTemporaryObject(menuComponent, parent);
            const ap = {name: "Home", available: true, signal: 74, protected: true, saved: true, active: false, advanced: false};
            menu.network.networks = [
                Object.assign({}, ap, {uuid: "work-id", profileLabel: "Desk"}),
                Object.assign({}, ap, {uuid: "guest-id", profileLabel: "Guest"})
            ];
            menu.visible = true;
            tryCompare(menu, "reveal", 1);
            const choices = findChild(menu, "savedNetworks");
            compare(choices.count, 2);
            for (const [i, label, uuid] of [[0, "Desk", "work-id"], [1, "Guest", "guest-id"]]) {
                const button = choices.itemAt(i);
                compare(button.label, "Home");
                compare(button.detail, label + " · Saved");
                compare(button.Accessible.description, label + " · Saved, 74%");
                mouseClick(button);
                compare(menu.network.requestedUuid, uuid);
            }
        }

        function test_saved_network_accessibility_includes_availability() {
            const menu = createTemporaryObject(menuComponent, parent);
            const saved = {name: "Home", saved: true, available: false, active: false};
            menu.network.networks = [saved, Object.assign({}, saved, {name: "Work", hidden: true})];
            menu.visible = true;
            tryCompare(menu, "reveal", 1);
            const choices = findChild(menu, "savedNetworks");
            compare(choices.itemAt(0).Accessible.description, "Saved, Not in range");
            compare(choices.itemAt(1).Accessible.description, "Saved, Hidden");
        }

        function test_connected_profile_can_be_inspected_without_reconnecting() {
            const menu = createTemporaryObject(menuComponent, parent);
            const name = "Household wireless profile for the upstairs office";
            const active = {name: "Home", uuid: "work-id", profileLabel: name, active: true,
                            available: true, signal: 74, protected: true, saved: true, advanced: false};
            menu.network.networks = [active, Object.assign({}, active, {active: false, uuid: "guest-id", profileLabel: "Guest"})];
            menu.visible = true;
            tryCompare(menu, "reveal", 1);
            const connected = findChild(menu, "activeNetworks").itemAt(0);
            const guest = findChild(menu, "savedNetworks").itemAt(0);
            const indicator = findChild(connected, "menuSelectionIndicator");
            verify(indicator !== null);
            compare(indicator.visible, true);
            compare(connected.badgeColor, Qt.color(Theme.mutedStrong));
            const status = findText(connected.contentItem, "Connected");
            verify(status !== null);
            const indicatorRight = indicator.mapToItem(connected.contentItem, indicator.width, 0).x;
            const statusLeft = status.mapToItem(connected.contentItem, 0, 0).x;
            compare(statusLeft - indicatorRight, 6);
            compare(findChild(guest, "menuSelectionIndicator").visible, false);
            const tip = connected.data.find(item => item instanceof Components.ShellToolTip);
            verify(tip !== undefined);
            const detail = findText(connected.contentItem, name);
            verify(detail !== null && detail.truncated);
            let activations = 0;
            connected.triggered.connect(() => activations++);

            mouseMove(connected, connected.width / 2, connected.height / 2);
            tryCompare(tip, "opened", true);
            compare(tip.contentItem.text, name);
            verify(!tip.contentItem.truncated);
            mouseClick(connected);
            mouseMove(guest, guest.width / 2, guest.height / 2);
            guest.forceActiveFocus(Qt.TabFocusReason);
            tryCompare(tip, "visible", false);
            keyClick(Qt.Key_Backtab);
            tryCompare(connected, "visualFocus", true);
            tryCompare(tip, "opened", true);
            keyClick(Qt.Key_Return);
            keyClick(Qt.Key_Enter);
            keyClick(Qt.Key_Space);
            compare(activations, 0);
            compare(menu.network.requestedUuid, "");
            keyClick(Qt.Key_Tab);
            keyClick(Qt.Key_Return);
            compare(menu.network.requestedUuid, "guest-id");
        }

        function findText(item, text) {
            if (item instanceof Text && item.text === text)
                return item;
            for (const child of item.children) {
                const match = findText(child, text);
                if (match)
                    return match;
            }
            return null;
        }

        function test_reopen_keeps_last_known_choices_disabled_until_detail_arrives() {
            const menu = createTemporaryObject(menuComponent, parent);
            menu.network.networks = [{name: "Home", uuid: "old-id", available: true, signal: 54,
                                      protected: true, saved: true, active: false, advanced: false}];
            menu.network.detailsAvailable = false;
            menu.network.loading = true;
            menu.visible = true;
            tryCompare(menu, "reveal", 1);
            const choice = findChild(menu, "savedNetworks").itemAt(0);
            verify(findChild(menu, "networkActionLabel").visible);
            verify(!choice.enabled);
            mouseClick(choice);
            compare(menu.network.requestedUuid, "");
            menu.network.detailsAvailable = true;
            menu.network.loading = false;
            verify(choice.enabled);
            mouseClick(choice);
            compare(menu.network.requestedUuid, "old-id");
        }

        function test_external_text_is_literal_data() {
            return [
                { tag: "markup", name: "<b>Home</b>" },
                { tag: "unclosed-markup", name: "<b>Home" },
                { tag: "angle-brackets", name: "Home & <Office>" },
                { tag: "unicode-newline", name: "Café:東京\\\n<b>" }
            ];
        }

        function test_external_text_is_literal(data) {
            const menu = createTemporaryObject(menuComponent, parent);
            verify(menu !== null);
            menu.selectedNetwork = { name: data.name, requiresSsid: false, protected: true };
            menu.network.actionLabel = "Connecting to " + data.name + "…";
            menu.network.error = "Could not connect to " + data.name;

            const expectations = [
                ["networkCredentialsTitle", "Connect to " + data.name],
                ["networkActionLabel", menu.network.actionLabel],
                ["networkError", menu.network.error]
            ];
            for (const expectation of expectations) {
                const label = findChild(menu, expectation[0]);
                verify(label !== null);
                compare(label.text, expectation[1]);
                compare(label.textFormat, Text.PlainText);
            }
        }

        function test_disconnect_button_and_escape_during_credentials() {
            const menu = createTemporaryObject(menuComponent, parent);
            const active = {name: "Home", uuid: "home-id", device: "wlan0", active: true,
                            available: true, signal: 82, protected: true, saved: true, advanced: false};
            const protectedAp = {name: "Cafe", uuid: "", device: "wlan0", active: false,
                                 available: true, signal: 60, protected: true, saved: false, advanced: false};
            menu.network.networks = [active, protectedAp];
            menu.visible = true;
            tryCompare(menu, "reveal", 1);

            const disconnectButton = findChild(menu, "networkDisconnectButton");
            verify(disconnectButton !== null && disconnectButton.visible);
            compare(disconnectButton.Accessible.name, "Disconnect from Home");
            const connected = findChild(menu, "activeNetworks").itemAt(0);
            compare(connected.Accessible.description, "Connected");
            menu.network.detailsAvailable = false;
            compare(connected.Accessible.description, "Last known");
            menu.network.detailsAvailable = true;
            mouseClick(disconnectButton);
            compare(menu.network.disconnectedDevice, "wlan0");

            const choices = findChild(menu, "nearbyNetworks");
            mouseClick(choices.itemAt(0));
            compare(menu.enteringCredentials, true);
            compare(menu.dismissOnEscape, false);
            keyClick(Qt.Key_Escape);
            compare(menu.enteringCredentials, false);
            compare(menu.visible, true);
            compare(menu.closing, false);
            keyClick(Qt.Key_Escape);
            tryCompare(menu, "visible", false);
        }

        function test_credentials_cancel_guards_deferred_focus_and_ssid_enter() {
            const menu = createTemporaryObject(menuComponent, parent);
            const protectedHidden = {name: "Hidden", uuid: "", device: "wlan0", active: false,
                                     available: true, signal: 70, protected: true, requiresSsid: true,
                                     saved: false, advanced: false};
            const openHidden = {name: "HiddenOpen", uuid: "", device: "wlan0", active: false,
                                available: true, signal: 70, protected: false, requiresSsid: true,
                                saved: false, advanced: false};
            menu.visible = true;
            tryCompare(menu, "reveal", 1);

            const ssidField = findChild(menu, "networkSsidField");
            const passwordField = findChild(menu, "networkPasswordField");
            verify(ssidField !== null && passwordField !== null);

            // Cancelling credentials before Qt.callLater runs must not focus hidden fields.
            menu.requestCredentials(protectedHidden);
            menu.clearCredentials();
            wait(50);
            compare(ssidField.activeFocus, false);
            compare(passwordField.activeFocus, false);

            // Pressing Enter in SSID advances to password when protected.
            menu.requestCredentials(protectedHidden);
            tryCompare(ssidField, "activeFocus", true);
            ssidField.text = "CorpHidden";
            keyClick(Qt.Key_Return);
            tryCompare(passwordField, "activeFocus", true);
            compare(menu.network.requestedSsid, "");

            // Pressing Enter in SSID submits directly for an open hidden network.
            menu.requestCredentials(openHidden);
            tryCompare(ssidField, "activeFocus", true);
            ssidField.text = "GuestHidden";
            keyClick(Qt.Key_Return);
            compare(menu.network.requestedSsid, "GuestHidden");
            compare(menu.enteringCredentials, false);
        }
    }
}
