import QtQuick
import Quickshell
import Quickshell.Io

Scope {
    id: root

    enum MenuSnapshot { Stale, ScanPending, Current }

    readonly property bool connected: _summary.connected ?? false
    readonly property string connectionName: _summary.connectionName ?? ""
    readonly property string connectionType: _summary.connectionType ?? ""
    readonly property string deviceName: _details.deviceName ?? ""
    readonly property string icon: !available ? "\uf071" : connected ? (connectionType === "wifi" ? "\uf1eb" : "\uf6ff") : "\uf127"
    property bool available: false
    property bool menuOpen: false
    readonly property bool detailsAvailable: available && _snapshot === NetworkState.Current
    readonly property bool wifiEnabled: _details.wifiEnabled ?? false
    readonly property bool wifiHardwareEnabled: _details.wifiHardwareEnabled ?? false
    readonly property bool wifiAvailable: _details.wifiAvailable ?? false
    readonly property var adapters: _details.adapters ?? []
    readonly property var networks: _details.networks ?? []
    readonly property var connections: _details.connections ?? []
    readonly property string connectivity: _details.connectivity ?? "unknown"
    readonly property bool loading: statusQuery.responseMode !== "" || statusQuery.running
    readonly property bool busy: working && operation !== "scan"
    readonly property bool scanning: working && operation === "scan"
    readonly property bool working: operation !== "" || actionProcess.running
    readonly property string error: actionError || statusError
    property string operation: ""
    property string actionLabel: ""
    property string actionError: ""
    property string statusError: ""
    property string pendingRequest: ""
    property var pendingNetwork: null
    property double lastScan: 0
    property var _summary: ({})
    property var _details: ({})
    property int _snapshot: NetworkState.Stale
    readonly property bool _canAct: detailsAvailable && !working
    readonly property string _startError: "Cannot start the network helper. Check that Python is installed and executable."
    property bool _monitorFallbackPolling: false
    readonly property int _monitorBaseBackoffMs: 5000
    readonly property int _monitorMaxBackoffMs: 60000
    readonly property int _monitorMaxRestarts: 5
    property int _monitorRestartFailures: 0
    readonly property string helperPath: decodeURIComponent(Qt.resolvedUrl("../helpers/network_helper.py").toString().replace(/^file:\/\//, ""))

    signal credentialsRequested(var accessPoint)

    function clearError() {
        actionError = "";
    }

    function refresh() {
        refreshQueue.request();
    }

    onMenuOpenChanged: {
        _snapshot = menuOpen && Date.now() - lastScan > 10000 ? NetworkState.ScanPending : NetworkState.Stale;
        if (menuOpen) {
            refresh();
        } else {
            // A late reply can still update the bar, never the next menu visit.
            if (statusQuery.responseMode === "status")
                statusQuery.responseMode = "summary";
            scanSettled.stop();
        }
    }

    onAvailableChanged: {
        if (available && !monitorProcess.running && !monitorRestart.running && _monitorRestartFailures >= _monitorMaxRestarts) {
            _monitorRestartFailures = 0;
            monitorProcess.running = true;
        }
    }

    function rescan() {
        if (working)
            return;

        if (!detailsAvailable || !wifiAvailable || !wifiEnabled) {
            refresh();
            return;
        }
        lastScan = Date.now();
        runAction({
            "operation": "scan"
        }, "Scanning for Wi-Fi networks…");
    }

    function setWifiEnabled(enabled) {
        if (!_canAct || !wifiAvailable)
            return;

        if (enabled && !wifiHardwareEnabled) {
            actionError = "Wi-Fi is blocked by a hardware switch or airplane mode.";
            return;
        }
        runAction({
            "operation": "wifi",
            "enabled": enabled
        }, enabled ? "Enabling Wi-Fi…" : "Disabling Wi-Fi…");
    }

    function disconnectNetwork(accessPoint) {
        if (!_canAct || !accessPoint || !accessPoint.device)
            return;

        runAction({
            "operation": "disconnect",
            "network": {
                "device": accessPoint.device
            }
        }, "Disconnecting from " + (accessPoint.name || accessPoint.device) + "…");
    }

    function connectNetwork(accessPoint, password, ssid) {
        if (!_canAct || !wifiEnabled)
            return;

        if (accessPoint.advanced) {
            actionError = "This network requires Advanced settings.";
            return;
        }
        runAction({
            "operation": "connect",
            "network": accessPoint,
            "password": password || "",
            "ssid": ssid || ""
        }, "Connecting to " + (ssid || accessPoint.name) + "…");
    }

    function runAction(request, label) {
        if (!_canAct)
            return;

        actionError = "";
        operation = request.operation;
        actionLabel = label;
        pendingNetwork = operation === "connect" ? request.network : null;
        pendingRequest = JSON.stringify(request) + "\n";
        actionProcess.stdinEnabled = true;
        actionProcess.running = true;
    }

    function readResult(text) {
        try {
            const result = JSON.parse(text);
            if (typeof result?.ok !== "boolean" || (result.error !== undefined && typeof result.error !== "string"))
                return {};
            return result;
        } catch (_) {
            return {
                "ok": false,
                "error": "The network helper did not respond. Check Python and NetworkManager."
            };
        }
    }

    Component.onCompleted: refresh()

    RefreshQueue {
        id: refreshQueue

        blocked: root.loading || root.working
        onReady: {
            statusQuery.responseMode = root.menuOpen ? "status" : "summary";
            statusQuery.exec(["python3", "-B", root.helperPath, statusQuery.responseMode]);
        }
    }

    Process {
        id: statusQuery
        objectName: "networkStatusProcess"

        property string responseMode: ""

        function validNetwork(ap) {
            return typeof ap?.name === "string" && typeof ap.device === "string"
                && typeof ap.id === "string" && typeof ap.uuid === "string"
                && typeof ap.ssid === "string" && typeof ap.bssid === "string"
                && typeof ap.security === "string" && Number.isFinite(ap.signal)
                && (ap.profileLabel === undefined || typeof ap.profileLabel === "string")
                && typeof ap.available === "boolean" && typeof ap.active === "boolean"
                && typeof ap.saved === "boolean" && typeof ap.advanced === "boolean"
                && typeof ap.requiresSsid === "boolean" && typeof ap.protected === "boolean";
        }

        function validState(state, detailed) {
            if (typeof state?.connected !== "boolean" || typeof state.connectionName !== "string" || typeof state.connectionType !== "string")
                return false;
            if (!detailed)
                return true;
            return typeof state.deviceName === "string" && typeof state.connectivity === "string"
                && typeof state.wifiEnabled === "boolean" && typeof state.wifiHardwareEnabled === "boolean" && typeof state.wifiAvailable === "boolean"
                && Array.isArray(state.adapters) && state.adapters.every(a => typeof a?.name === "string" && typeof a.managed === "boolean")
                && Array.isArray(state.connections) && state.connections.every(c => typeof c?.name === "string"
                    && typeof c.type === "string" && typeof c.device === "string" && typeof c.uuid === "string")
                && Array.isArray(state.networks) && state.networks.every(validNetwork);
        }

        function complete(code, result) {
            if (!responseMode)
                return;
            const detailed = responseMode === "status";
            const scan = detailed && root._snapshot === NetworkState.ScanPending;
            responseMode = "";
            const ok = code === 0 && result.ok === true && validState(result.state, detailed);
            if (ok) {
                root._summary = result.state;
                if (detailed)
                    root._details = result.state;
            }
            if (detailed)
                root._snapshot = ok ? NetworkState.Current : NetworkState.Stale;
            root.available = ok;
            root.statusError = ok ? "" : result.error || "NetworkManager status is unavailable.";
            if (scan && ok && root.wifiAvailable && root.wifiEnabled)
                root.rescan();
        }

        // FailedToStart emits runningChanged without an exited signal.
        onRunningChanged: {
            if (!running && responseMode)
                complete(-1, { error: root._startError });
        }
        onExited: code => complete(code, root.readResult(statusOutput.text))

        stdout: StdioCollector {
            id: statusOutput
        }

        stderr: StdioCollector {}
    }

    Process {
        id: actionProcess
        objectName: "networkActionProcess"

        command: ["python3", "-B", root.helperPath, "action"]

        function clearAndRefresh() {
            root.pendingRequest = "";
            root.pendingNetwork = null;
            root.actionLabel = "";
            root.operation = "";
            stdinEnabled = false;
            root.refresh();
        }

        onRunningChanged: {
            if (!running && root.operation) {
                root.available = false;
                root.actionError = root._startError;
                clearAndRefresh();
            }
        }
        onStarted: {
            write(root.pendingRequest);
            root.pendingRequest = "";
            stdinEnabled = false;
        }
        onExited: code => {
            if (!root.operation)
                return;
            const result = root.readResult(actionOutput.text);
            if (code !== 0 || result.ok !== true) {
                root.actionError = result.error || "The network operation failed.";
                if (result.needsPassword === true && root.pendingNetwork)
                    root.credentialsRequested(root.pendingNetwork);
            }
            const scanned = root.operation === "scan";
            clearAndRefresh();
            if (scanned && root.menuOpen)
                scanSettled.restart();
        }

        stdout: StdioCollector {
            id: actionOutput
        }

        stderr: StdioCollector {}
    }

    Process {
        id: monitorProcess
        objectName: "networkMonitorProcess"

        command: ["nmcli", "monitor"]
        running: true
        onRunningChanged: {
            if (running) {
                monitorRestart.stop();
            } else {
                root._monitorFallbackPolling = true;
                if (root._monitorRestartFailures < root._monitorMaxRestarts) {
                    monitorRestart.interval = Math.min(
                        root._monitorBaseBackoffMs * Math.pow(2, root._monitorRestartFailures),
                        root._monitorMaxBackoffMs
                    );
                    root._monitorRestartFailures += 1;
                    monitorRestart.restart();
                } else {
                    monitorRestart.stop();
                }
            }
        }

        stdout: SplitParser {
            id: monitorOutput
            onRead: {
                if (monitorProcess.running) {
                    root._monitorFallbackPolling = false;
                    root._monitorRestartFailures = 0;
                }
                monitorDebounce.restart();
            }
        }
    }

    Timer {
        id: monitorDebounce
        objectName: "networkMonitorDebounce"

        interval: 500
        repeat: false
        onTriggered: root.refresh()
    }

    Timer {
        id: monitorRestart
        objectName: "networkMonitorRestart"

        interval: 5000
        repeat: false
        onTriggered: monitorProcess.running = true
    }

    Timer {
        id: scanSettled
        objectName: "networkScanSettled"

        interval: 2500
        onTriggered: root.refresh()
    }

    Timer {
        id: pollTimer
        objectName: "networkPollTimer"

        interval: 10000
        repeat: true
        running: root.menuOpen || !monitorProcess.running || !root.available || root._monitorFallbackPolling
        onTriggered: root.refresh()
    }
}
