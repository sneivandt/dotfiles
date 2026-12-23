import QtQuick
import "../lib/Theme.js" as Theme

Canvas {
    required property var values
    required property color accentColor
    required property color accentBackground
    property bool compact: false

    onValuesChanged: requestPaint()
    onAccentColorChanged: requestPaint()
    onAccentBackgroundChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()
    onVisibleChanged: {
        if (visible)
            requestPaint();
    }
    onPaint: {
        const context = getContext("2d");
        context.reset();
        if (values.length < 2 || width <= 0 || height <= 0)
            return;

        let low = Number(values[0]);
        let high = low;
        for (let i = 1; i < values.length; ++i) {
            low = Math.min(low, Number(values[i]));
            high = Math.max(high, Number(values[i]));
        }
        const spread = Math.max(high - low, Math.max(high * 0.01, 0.01));
        const rightPad = compact ? 1 : 5;
        const plotWidth = Math.max(1, width - rightPad);
        const xFor = index => index * plotWidth / (values.length - 1);
        const yFor = value => 5 + (high - Number(value)) / spread * (height - 10);

        context.strokeStyle = Theme.borderSubtle;
        context.lineWidth = 1;
        for (let line = 1; !compact && line < 3; ++line) {
            const y = Math.round(line * height / 3) + 0.5;
            context.beginPath();
            context.moveTo(0, y);
            context.lineTo(plotWidth, y);
            context.stroke();
        }

        context.beginPath();
        context.moveTo(0, height);
        for (let point = 0; point < values.length; ++point)
            context.lineTo(xFor(point), yFor(values[point]));
        context.lineTo(plotWidth, height);
        context.closePath();
        const fill = context.createLinearGradient(0, 0, 0, height);
        fill.addColorStop(0, accentBackground);
        fill.addColorStop(1, "transparent");
        context.fillStyle = fill;
        context.fill();

        context.beginPath();
        context.moveTo(0, yFor(values[0]));
        for (let index = 1; index < values.length; ++index)
            context.lineTo(xFor(index), yFor(values[index]));
        context.strokeStyle = accentColor;
        context.lineWidth = compact ? 1.5 : 2;
        context.lineJoin = "round";
        context.lineCap = "round";
        context.stroke();

        if (compact)
            return;
        const lastX = xFor(values.length - 1);
        const lastY = yFor(values[values.length - 1]);
        context.beginPath();
        context.arc(lastX, lastY, 5, 0, Math.PI * 2);
        context.fillStyle = accentBackground;
        context.fill();
        context.beginPath();
        context.arc(lastX, lastY, 2.75, 0, Math.PI * 2);
        context.fillStyle = accentColor;
        context.fill();
    }
}
