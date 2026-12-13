function preferredInState(players, state) {
    const matches = players.filter(player => player.playbackState === state);
    return matches.find(player => player.dbusName.toLowerCase().includes("spotify")) || matches[0] || null;
}

function control(player, action) {
    if (!player)
        return;
    if (action === "previous" && player.canGoPrevious)
        player.previous();
    else if (action === "next" && player.canGoNext)
        player.next();
    else if (action === "play-pause" && player.canTogglePlaying)
        player.togglePlaying();
}

function select(model, playing, paused) {
    const players = model.values;
    return preferredInState(players, playing) || preferredInState(players, paused);
}
