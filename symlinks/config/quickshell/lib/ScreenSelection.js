function select(screens, focusedMonitor, currentScreen) {
    if (!screens || screens.length === 0)
        return null;
    if (focusedMonitor) {
        const output = screens.find(screen => screen && screen.name === focusedMonitor.name);
        if (output)
            return output;
    }
    if (currentScreen && screens.includes(currentScreen))
        return currentScreen;
    return screens[0];
}
