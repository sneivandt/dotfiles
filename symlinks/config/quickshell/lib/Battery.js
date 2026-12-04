function icon(available, charging, fullyCharged, charge) {
    if (charging)
        return "\uf0e7";
    if (!available)
        return "\uf128";
    if (fullyCharged)
        return "\uf240";
    if (charge <= 0.15)
        return "\uf244";
    if (charge <= 0.35)
        return "\uf243";
    if (charge <= 0.6)
        return "\uf242";
    if (charge <= 0.85)
        return "\uf241";
    return "\uf240";
}

function healthPercentage(battery, devices) {
    let total = 0;
    let count = 0;
    const list = devices || [];
    for (let i = 0; i < list.length; i++) {
        const device = list[i];
        if (device && device.ready && device.isLaptopBattery && device.healthSupported && Number.isFinite(device.healthPercentage) && device.healthPercentage > 0) {
            total += device.healthPercentage;
            count += 1;
        }
    }
    if (count > 0)
        return total / count;
    if (battery && battery.ready && battery.healthSupported && Number.isFinite(battery.healthPercentage) && battery.healthPercentage > 0)
        return battery.healthPercentage;
    return -1;
}
