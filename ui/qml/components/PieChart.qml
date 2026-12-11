import QtQuick
import QtQuick.Layouts
import AgentManage

Item {
    id: root
    property var slices: [] // [{ label, value, color, subtext }]
    property string centerTitle: ""
    property string centerSubtitle: ""
    property string emptyText: "暂无占比数据"

    property real animProgress: 1.0
    property int hoverIndex: -1
    property int lastHoverIndex: -1
    property real hoverProgress: 0.0

    function replayAnimation() {
        hoverIndex = -1
        lastHoverIndex = -1
        hoverProgress = 0.0
        animProgress = 0.0
        sweepAnim.restart()
        pieCanvas.requestPaint()
    }

    onSlicesChanged: replayAnimation()
    onAnimProgressChanged: pieCanvas.requestPaint()
    onHoverProgressChanged: pieCanvas.requestPaint()
    onHoverIndexChanged: {
        hoverAnim.stop()
        if (hoverIndex >= 0) {
            lastHoverIndex = hoverIndex
            hoverAnim.from = 0.0
            hoverAnim.to = 1.0
            hoverAnim.duration = 140
            hoverAnim.restart()
        } else {
            hoverAnim.from = hoverProgress
            hoverAnim.to = 0.0
            hoverAnim.duration = 130
            hoverAnim.restart()
        }
        pieCanvas.requestPaint()
    }

    NumberAnimation {
        id: sweepAnim
        target: root
        property: "animProgress"
        from: 0.0
        to: 1.0
        duration: 460
        easing.type: Easing.OutCubic
    }

    NumberAnimation {
        id: hoverAnim
        target: root
        property: "hoverProgress"
        from: 0.0
        to: 1.0
        duration: 140
        easing.type: Easing.OutCubic
    }

    Connections {
        target: Theme
        function onIsDarkChanged() { pieCanvas.requestPaint() }
    }

    function totalValue() {
        var sum = 0.0
        var arr = slices || []
        for (var i = 0; i < arr.length; i++) {
            sum += Math.max(0.0, Number(arr[i].value || 0))
        }
        return sum
    }

    function formatVal(v) {
        var n = Number(v || 0)
        if (n >= 1000000) return (n / 1000000).toFixed(2) + "M"
        if (n >= 1000) return (n / 1000).toFixed(1) + "k"
        return String(Math.round(n))
    }

    RowLayout {
        anchors.fill: parent
        spacing: 14

        // Donut Canvas Area
        Item {
            id: canvasBox
            Layout.preferredWidth: Math.min(185, Math.max(130, root.height - 8))
            Layout.fillHeight: true

            Canvas {
                id: pieCanvas
                anchors.fill: parent
                antialiasing: true
                onWidthChanged: requestPaint()
                onHeightChanged: requestPaint()

                onPaint: {
                    var ctx = getContext("2d")
                    ctx.reset()

                    var arr = root.slices || []
                    var total = root.totalValue()
                    var cx = width / 2
                    var cy = height / 2
                    var outerR = Math.max(28, Math.min(width, height) / 2 - 12)
                    var innerR = outerR * 0.60

                    if (arr.length === 0 || total <= 0) {
                        ctx.strokeStyle = Theme.hairline.toString()
                        ctx.lineWidth = outerR - innerR
                        ctx.beginPath()
                        ctx.arc(cx, cy, (outerR + innerR) / 2, 0, Math.PI * 2)
                        ctx.stroke()

                        ctx.fillStyle = Theme.textMuted.toString()
                        ctx.font = "11px 'Microsoft YaHei UI'"
                        ctx.textAlign = "center"
                        ctx.fillText(root.emptyText, cx, cy + 4)
                        return
                    }

                    var startAngle = -Math.PI / 2
                    var sweepTotal = Math.PI * 2 * root.animProgress

                    for (var i = 0; i < arr.length; i++) {
                        var v = Math.max(0.0, Number(arr[i].value || 0))
                        if (v <= 0) continue
                        var sliceAngle = (v / total) * sweepTotal
                        // Enforce minimal visual sliver when non-zero
                        var drawSpan = Math.max(sliceAngle, 0.015)
                        var endAngle = startAngle + sliceAngle
                        var midAngle = startAngle + sliceAngle * 0.5
                        var sliceHover = (i === root.hoverIndex)
                            ? root.hoverProgress
                            : ((root.hoverIndex < 0 && i === root.lastHoverIndex) ? root.hoverProgress : 0.0)
                        var offset = 6.0 * sliceHover
                        var ox = cx + Math.cos(midAngle) * offset
                        var oy = cy + Math.sin(midAngle) * offset

                        ctx.fillStyle = String(arr[i].color || Theme.accent)
                        ctx.beginPath()
                        ctx.arc(ox, oy, outerR, startAngle, startAngle + drawSpan, false)
                        ctx.arc(ox, oy, innerR, startAngle + drawSpan, startAngle, true)
                        ctx.closePath()
                        ctx.fill()

                        startAngle = endAngle
                    }

                    // Center label
                    var hSlice = (root.hoverIndex >= 0 && root.hoverIndex < arr.length) ? arr[root.hoverIndex] : null
                    var mainText = hSlice ? root.formatVal(hSlice.value) : root.centerTitle
                    var subText = hSlice ? ((Number(hSlice.value || 0) / total * 100).toFixed(1) + "%") : root.centerSubtitle

                    ctx.fillStyle = Theme.textPrimary.toString()
                    ctx.font = "bold 15px 'Segoe UI'"
                    ctx.textAlign = "center"
                    ctx.fillText(mainText, cx, cy + (subText.length > 0 ? -2 : 5))

                    if (subText.length > 0) {
                        ctx.fillStyle = Theme.textMuted.toString()
                        ctx.font = "11px 'Microsoft YaHei UI'"
                        ctx.fillText(subText, cx, cy + 16)
                    }
                }
            }

            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                onExited: root.hoverIndex = -1
                onPositionChanged: function(mouse) {
                    var arr = root.slices || []
                    var total = root.totalValue()
                    if (arr.length === 0 || total <= 0) {
                        root.hoverIndex = -1
                        return
                    }
                    var cx = width / 2
                    var cy = height / 2
                    var dx = mouse.x - cx
                    var dy = mouse.y - cy
                    var dist = Math.sqrt(dx * dx + dy * dy)
                    var outerR = Math.max(28, Math.min(width, height) / 2 - 12)
                    var innerR = outerR * 0.60
                    if (dist < innerR * 0.85 || dist > outerR + 8) {
                        root.hoverIndex = -1
                        return
                    }
                    var angle = Math.atan2(dy, dx) + Math.PI / 2
                    if (angle < 0) angle += Math.PI * 2
                    var ratio = angle / (Math.PI * 2)
                    var acc = 0.0
                    var found = -1
                    for (var i = 0; i < arr.length; i++) {
                        var v = Math.max(0.0, Number(arr[i].value || 0))
                        acc += v / total
                        if (ratio <= acc) {
                            found = i
                            break
                        }
                    }
                    root.hoverIndex = found
                }
            }
        }

        // Clean Right Legend
        Flickable {
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentHeight: legendCol.implicitHeight
            clip: true

            ColumnLayout {
                id: legendCol
                width: parent.width
                spacing: 6

                Repeater {
                    model: root.slices || []
                    delegate: Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 26
                        radius: 7
                        color: root.hoverIndex === index ? Theme.accentSoft : Theme.navIdle
                        Behavior on color { ColorAnimation { duration: 100 } }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 6
                            anchors.rightMargin: 6
                            spacing: 7

                            Rectangle {
                                width: 9; height: 9; radius: 5
                                color: modelData.color || Theme.accent
                            }
                            Text {
                                text: modelData.label || ""
                                font.pixelSize: 11
                                font.weight: root.hoverIndex === index ? Font.DemiBold : Font.Normal
                                color: Theme.textPrimary
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                            Text {
                                property real total: root.totalValue()
                                property real pct: total > 0 ? (Number(modelData.value || 0) / total * 100.0) : 0.0
                                text: root.formatVal(modelData.value) + " (" + pct.toFixed(pct < 1 && pct > 0 ? 2 : 1) + "%)"
                                font.pixelSize: 11
                                color: Theme.textSecondary
                            }
                        }

                        MouseArea {
                            anchors.fill: parent
                            hoverEnabled: true
                            onEntered: root.hoverIndex = index
                            onExited: if (root.hoverIndex === index) root.hoverIndex = -1
                        }
                    }
                }
            }
        }
    }
}
