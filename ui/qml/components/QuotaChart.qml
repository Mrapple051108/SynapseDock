import QtQuick
import AgentManage

Item {
    id: root
    property var points: [] // [{ date, value, secondary_value, extra, label }]
    property string chartType: "bar" // bar | area
    property string valuePrefix: ""
    property string valueSuffix: ""
    property color lineColor: Theme.accent
    property color secondaryColor: Theme.accentSecondary
    property string emptyText: "暂无可视化数据"

    property real animProgress: 1.0
    property int hoverIndex: -1
    property int lastHoverIndex: -1
    property real hoverAlpha: root.hoverIndex >= 0 ? 1.0 : 0.0

    Behavior on hoverAlpha { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }

    function replayAnimation() {
        hoverIndex = -1
        lastHoverIndex = -1
        animProgress = 0.0
        anim.restart()
        chartCanvas.requestPaint()
    }

    onPointsChanged: replayAnimation()
    onChartTypeChanged: replayAnimation()
    onLineColorChanged: chartCanvas.requestPaint()
    onAnimProgressChanged: chartCanvas.requestPaint()
    onHoverAlphaChanged: chartCanvas.requestPaint()
    onHoverIndexChanged: {
        if (hoverIndex >= 0) lastHoverIndex = hoverIndex
        chartCanvas.requestPaint()
    }

    NumberAnimation {
        id: anim
        target: root
        property: "animProgress"
        from: 0.0
        to: 1.0
        duration: 420
        easing.type: Easing.OutCubic
    }

    Connections {
        target: Theme
        function onIsDarkChanged() { chartCanvas.requestPaint() }
    }

    Canvas {
        id: chartCanvas
        anchors.fill: parent
        antialiasing: true

        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()

        onPaint: {
            var ctx = getContext("2d")
            ctx.reset()

            var pts = root.points || []
            if (pts.length === 0) {
                ctx.fillStyle = Theme.textMuted.toString()
                ctx.font = "13px 'Microsoft YaHei UI'"
                ctx.textAlign = "center"
                ctx.fillText(root.emptyText, width / 2, height / 2)
                return
            }

            var padL = 54
            var padR = 20
            var padT = 20
            var padB = 34
            var cw = Math.max(40, width - padL - padR)
            var ch = Math.max(40, height - padT - padB)

            // Find min/max
            var maxVal = 0.0
            for (var i = 0; i < pts.length; i++) {
                var v = Number(pts[i].value || 0)
                if (v > maxVal) maxVal = v
            }
            if (maxVal <= 0.0) maxVal = 1.0
            maxVal = maxVal * 1.15

            // Horizontal gridlines + Y labels
            var gridCount = 4
            ctx.lineWidth = 1
            ctx.font = "10px 'Segoe UI'"
            ctx.textAlign = "right"
            for (var g = 0; g <= gridCount; g++) {
                var ratio = g / gridCount
                var gy = padT + ch - ratio * ch
                ctx.strokeStyle = Theme.isDark ? "rgba(255,255,255,0.07)" : "rgba(15,23,42,0.07)"
                ctx.beginPath()
                ctx.moveTo(padL, gy)
                ctx.lineTo(padL + cw, gy)
                ctx.stroke()

                var labelVal = maxVal * ratio
                var formattedY = root.valuePrefix + (labelVal >= 100 ? labelVal.toFixed(0) : labelVal.toFixed(1)) + root.valueSuffix
                ctx.fillStyle = Theme.textMuted.toString()
                ctx.fillText(formattedY, padL - 8, gy + 3.5)
            }

            // Compute X coordinates (staggered wave bar rise when bar mode)
            var n = pts.length
            var xs = []
            var ys = []
            var staggerSpan = (n > 1) ? 0.28 : 0.0
            for (var k = 0; k < n; k++) {
                var xPos = (n === 1) ? (padL + cw * 0.5) : (padL + (k + 0.5) * (cw / n))
                var progressForPoint = root.animProgress
                if (root.chartType === "bar") {
                    var delay = (n > 1) ? (k / (n - 1)) * staggerSpan : 0.0
                    var localP = Math.max(0.0, Math.min(1.0, (root.animProgress - delay) / Math.max(0.01, 1.0 - staggerSpan)))
                    progressForPoint = 1.0 - Math.pow(1.0 - localP, 3)
                }
                var rawVal = Number(pts[k].value || 0) * progressForPoint
                var yPos = padT + ch - (rawVal / maxVal) * ch
                xs.push(xPos)
                ys.push(yPos)
            }

            if (root.chartType === "bar") {
                var slotW = cw / Math.max(1, n)
                var barW = Math.max(4, Math.min(28, slotW * 0.62))
                for (var b = 0; b < n; b++) {
                    var bx = xs[b] - barW / 2
                    var by = ys[b]
                    var bh = Math.max(2, (padT + ch) - by)

                    var grad = ctx.createLinearGradient(0, by, 0, padT + ch)
                    var cTop = (b === root.hoverIndex) ? root.secondaryColor.toString() : root.lineColor.toString()
                    var cBot = Qt.rgba(root.lineColor.r, root.lineColor.g, root.lineColor.b, 0.35).toString()
                    grad.addColorStop(0, cTop)
                    grad.addColorStop(1, cBot)

                    ctx.fillStyle = grad
                    ctx.beginPath()
                    var r = Math.min(5, barW / 2, bh / 2)
                    ctx.roundedRect(bx, by, barW, bh, r, r)
                    ctx.fill()
                }
            } else {
                // Area gradient fill
                if (n >= 2) {
                    var areaGrad = ctx.createLinearGradient(0, padT, 0, padT + ch)
                    areaGrad.addColorStop(0, Qt.rgba(root.lineColor.r, root.lineColor.g, root.lineColor.b, 0.34).toString())
                    areaGrad.addColorStop(1, Qt.rgba(root.lineColor.r, root.lineColor.g, root.lineColor.b, 0.02).toString())
                    ctx.fillStyle = areaGrad
                    ctx.beginPath()
                    ctx.moveTo(xs[0], padT + ch)
                    ctx.lineTo(xs[0], ys[0])
                    for (var s = 1; s < n; s++) {
                        ctx.lineTo(xs[s], ys[s])
                    }
                    ctx.lineTo(xs[n - 1], padT + ch)
                    ctx.closePath()
                    ctx.fill()
                }

                // Smooth stroke
                ctx.strokeStyle = root.lineColor.toString()
                ctx.lineWidth = 2.4
                ctx.beginPath()
                ctx.moveTo(xs[0], ys[0])
                for (var l = 1; l < n; l++) {
                    ctx.lineTo(xs[l], ys[l])
                }
                ctx.stroke()

                // Dots (only when sparse or hovered)
                for (var d = 0; d < n; d++) {
                    if (n <= 24 || d === root.hoverIndex) {
                        ctx.fillStyle = (d === root.hoverIndex) ? "#FFFFFF" : root.lineColor.toString()
                        ctx.strokeStyle = root.lineColor.toString()
                        ctx.lineWidth = 2
                        ctx.beginPath()
                        ctx.arc(xs[d], ys[d], d === root.hoverIndex ? 4.5 : 2.8, 0, Math.PI * 2)
                        ctx.fill()
                        if (d === root.hoverIndex) ctx.stroke()
                    }
                }
            }

            // X-axis date ticks (up to 6 evenly spaced)
            var maxTicks = Math.min(6, n)
            ctx.fillStyle = Theme.textMuted.toString()
            ctx.font = "10px 'Segoe UI'"
            ctx.textAlign = "center"
            for (var t = 0; t < maxTicks; t++) {
                var idx = (maxTicks === 1) ? 0 : Math.round(t * (n - 1) / (maxTicks - 1))
                var rawDate = String(pts[idx].date || "")
                var shortDate = rawDate.length >= 10 ? rawDate.slice(5, 10) : rawDate
                ctx.fillText(shortDate, xs[idx], padT + ch + 18)
            }

            // Hover crosshair & floating tooltip pill (with smooth fade)
            var drawHoverIdx = (root.hoverIndex >= 0 && root.hoverIndex < n)
                ? root.hoverIndex
                : ((root.hoverAlpha > 0.02 && root.lastHoverIndex >= 0 && root.lastHoverIndex < n) ? root.lastHoverIndex : -1)
            if (drawHoverIdx >= 0 && root.hoverAlpha > 0.02) {
                var hx = xs[drawHoverIdx]
                var hy = ys[drawHoverIdx]
                var hp = pts[drawHoverIdx]

                ctx.save()
                ctx.globalAlpha = root.hoverAlpha
                ctx.strokeStyle = Theme.isDark ? "rgba(255,255,255,0.22)" : "rgba(15,23,42,0.18)"
                ctx.lineWidth = 1
                ctx.beginPath()
                ctx.moveTo(hx, padT)
                ctx.lineTo(hx, padT + ch)
                ctx.stroke()

                var line1 = String(hp.date || "")
                var line2 = root.valuePrefix + Number(hp.value || 0).toFixed(root.valueSuffix === "%" || root.valueSuffix === " 次" ? 0 : 2) + root.valueSuffix
                if (hp.extra !== undefined && hp.extra !== null && Number(hp.extra) > 0) {
                    line2 += "  |  消费 " + root.valuePrefix + Number(hp.extra).toFixed(2)
                }
                if (hp.secondary_value !== undefined && hp.secondary_value !== null && Number(hp.secondary_value) > 0) {
                    line2 += "  |  充值 " + root.valuePrefix + Number(hp.secondary_value).toFixed(2)
                }

                ctx.font = "11px 'Microsoft YaHei UI'"
                var tw = Math.max(ctx.measureText(line1).width, ctx.measureText(line2).width) + 20
                var th = 42
                var tx = Math.min(Math.max(padL, hx - tw / 2), padL + cw - tw)
                var ty = Math.max(6, hy - th - 10)

                ctx.fillStyle = Theme.tooltipBg.toString()
                ctx.beginPath()
                ctx.roundedRect(tx, ty, tw, th, 8, 8)
                ctx.fill()

                ctx.fillStyle = "#94A3B8"
                ctx.textAlign = "left"
                ctx.font = "10px 'Segoe UI'"
                ctx.fillText(line1, tx + 10, ty + 16)

                ctx.fillStyle = "#F8FAFC"
                ctx.font = "bold 11px 'Microsoft YaHei UI'"
                ctx.fillText(line2, tx + 10, ty + 32)
                ctx.restore()
            }
        }
    }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        onExited: root.hoverIndex = -1
        onPositionChanged: function(mouse) {
            var pts = root.points || []
            if (pts.length === 0) {
                root.hoverIndex = -1
                return
            }
            var padL = 54
            var padR = 20
            var cw = Math.max(40, width - padL - padR)
            var relX = mouse.x - padL
            if (relX < 0 || relX > cw) {
                root.hoverIndex = -1
                return
            }
            var idx = Math.floor(relX / (cw / pts.length))
            root.hoverIndex = Math.max(0, Math.min(pts.length - 1, idx))
        }
    }
}
