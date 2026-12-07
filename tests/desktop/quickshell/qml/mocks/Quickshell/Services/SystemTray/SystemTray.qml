pragma Singleton
import QtQml

QtObject {
    property QtObject items: QtObject {
        property var values: []
    }

    function reset() {
        items.values = [];
    }
}
