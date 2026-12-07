pragma Singleton
import QtQml

QtObject {
    readonly property bool testMode: true
    property var screens: []
    property int inhibitReloadPopupCalls: 0
    property var reloadCalls: []

    signal reloadCompleted()
    signal reloadFailed(string errorString)

    function env(name) {
        return name === "HOME" ? "/fixture-home" : "";
    }

    function inhibitReloadPopup() {
        inhibitReloadPopupCalls++;
    }

    function reload(hard) {
        reloadCalls = reloadCalls.concat([Boolean(hard)]);
    }

    function reset() {
        screens = [];
        inhibitReloadPopupCalls = 0;
        reloadCalls = [];
    }
}
