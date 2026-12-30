import QtQuick
import Quickshell
import Quickshell.Io

Scope {
    id: root
    property var _snapshot: ({ quotes: [], missing: [], updated: 0 })
    readonly property var quotes: _snapshot.quotes
    readonly property var missingSymbols: _snapshot.missing ?? []
    readonly property int updated: _snapshot.updated
    property string error: ""
    property bool menuOpen: false
    property bool _queryActive: false
    readonly property int staleAfterSeconds: 15 * 60
    readonly property bool loading: _queryActive || query.running
    readonly property string helperPath: decodeURIComponent(Qt.resolvedUrl("../helpers/stocks.py").toString().replace(/^file:\/\//, ""))

    function refresh(force) {
        if (loading)
            return;
        _queryActive = true;
        const command = ["python3", "-B", helperPath];
        if (force === true)
            command.push("--force");
        query.exec(command);
    }

    function nonemptyText(value) {
        return typeof value === "string" && value.trim().length > 0;
    }

    function validQuote(quote) {
        return nonemptyText(quote?.symbol) && nonemptyText(quote.name) && nonemptyText(quote.prefix)
            && Number.isFinite(quote.price) && Number.isFinite(quote.change)
            && Number.isFinite(quote.updated) && quote.updated > 0
            && Number.isFinite(quote.yearLow) && Number.isFinite(quote.yearHigh)
            && Number.isFinite(quote.yearChange) && Number.isFinite(quote.historyStart)
            && Array.isArray(quote.history) && quote.history.length > 0 && quote.history.every(Number.isFinite);
    }

    function validSymbols(symbols) {
        return symbols === undefined || (Array.isArray(symbols) && symbols.every(nonemptyText));
    }

    function validSnapshot(payload) {
        return Number.isFinite(payload?.updated) && Array.isArray(payload.quotes) && payload.quotes.every(validQuote)
            && validSymbols(payload.missing) && validSymbols(payload.failed)
            && (payload.configWarning === undefined || typeof payload.configWarning === "string");
    }

    function quoteWarning(payload, refreshError) {
        if (payload.quotes.length === 0)
            return refreshError || "No quotes available. The market service may be offline.";
        if (payload.failed?.length)
            return "Refresh failed for " + payload.failed.join(", ") + ". Showing cached prices.";
        if (refreshError)
            return refreshError;
        if (payload.quotes.some(quote => Date.now() / 1000 - quote.updated >= staleAfterSeconds))
            return "Some market quotes are stale. Showing the last available prices.";
        return "";
    }

    onMenuOpenChanged: {
        if (menuOpen)
            refresh();
    }

    Process {
        id: query
        objectName: "marketQueryProcess"
        onRunningChanged: {
            if (!running && root._queryActive) {
                root._queryActive = false;
                root.error = "Cannot start the market helper. Check that Python and stocks.py are installed.";
            }
        }
        stdout: StdioCollector {
            id: output
        }
        stderr: StdioCollector {
            id: errors
        }
        onExited: code => {
            if (!root._queryActive)
                return;
            root._queryActive = false;
            const refreshError = code !== 0 ? (errors.text.trim() || "Could not refresh market data.") : "";
            let payload;
            try {
                payload = JSON.parse(output.text);
            } catch (error) {
                root.error = refreshError || "The market service returned invalid data.";
                console.warn(root.error, error.message);
                return;
            }
            if (!root.validSnapshot(payload)) {
                root.error = refreshError || "The market service returned an unexpected response.";
                console.warn(root.error);
                return;
            }
            root._snapshot = payload;
            root.error = [payload.configWarning, root.quoteWarning(payload, refreshError)].filter(Boolean).join("\n");
        }
    }
    Timer {
        objectName: "marketPollTimer"
        interval: 300000
        repeat: true
        running: root.menuOpen
        onTriggered: root.refresh()
    }
}
