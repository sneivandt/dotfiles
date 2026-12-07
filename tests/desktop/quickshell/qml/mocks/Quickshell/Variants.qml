import QtQml

QtObject {
    id: root

    property var model: []
    default property Component delegate
    property var instances: []
    property var _entries: []

    function _rebuild() {
        const nextItems = Array.isArray(model) ? model : [];
        const previous = _entries;
        const kept = [];
        const nextEntries = [];

        for (let i = 0; i < nextItems.length; i++) {
            const item = nextItems[i];
            const existing = previous.find(entry => entry.item === item);
            if (existing) {
                kept.push(existing);
                nextEntries.push(existing);
            } else if (delegate) {
                const instance = delegate.createObject(root, { modelData: item });
                if (instance)
                    nextEntries.push({ item: item, instance: instance });
            }
        }

        for (let i = 0; i < previous.length; i++) {
            if (!kept.includes(previous[i]) && previous[i].instance)
                previous[i].instance.destroy();
        }

        _entries = nextEntries;
        instances = nextEntries.map(entry => entry.instance);
    }

    function _clear() {
        for (let i = 0; i < _entries.length; i++) {
            if (_entries[i].instance)
                _entries[i].instance.destroy();
        }
        _entries = [];
        instances = [];
    }

    onModelChanged: _rebuild()
    onDelegateChanged: _rebuild()
    Component.onCompleted: _rebuild()
    Component.onDestruction: _clear()
}
