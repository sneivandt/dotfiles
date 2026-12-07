import QtQml

QtObject {
    enum Precision {
        Seconds = 0,
        Minutes = 1,
        Hours = 2
    }

    property int precision: SystemClock.Minutes
    property date date: new Date(2026, 3, 18, 12, 34, 0)
}
