pragma Singleton
import QtQml

QtObject {
    property var focusedMonitor: null
    property var activeToplevel: null
    property QtObject workspaces: QtObject {
        property var values: []
    }
    property var monitors: []
    property var dispatched: []

    function monitorFor(screen) {
        if (!screen)
            return null;
        for (let i = 0; i < monitors.length; i++) {
            const monitor = monitors[i];
            if (monitor && monitor.name === screen.name)
                return monitor;
        }
        return null;
    }

    function dispatch(command) {
        dispatched = dispatched.concat([String(command)]);
    }

    function reset() {
        focusedMonitor = null;
        activeToplevel = null;
        workspaces.values = [];
        monitors = [];
        dispatched = [];
    }
}
