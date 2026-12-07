pragma Singleton
import QtQml

QtObject {
    property QtObject players: QtObject {
        property var values: []
    }

    function reset() {
        players.values = [];
    }
}
