pragma Singleton
import QtQml

QtObject {
    function heuristicLookup(appId) {
        return appId === "code" ? {name: "Visual Studio Code"} : null;
    }
}
