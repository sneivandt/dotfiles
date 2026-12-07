pragma Singleton
import QtQml

QtObject {
    property var displayDevice: null
    property QtObject devices: QtObject {
        property var values: []
    }

    function reset() {
        displayDevice = null;
        devices.values = [];
    }
}
