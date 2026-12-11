import QtQuick
import QtQuick.Layouts
import AgentManage

Item {
    id: root

    property var visData: null
    property int selectedCluster: -1
    property var hoveredPoint: null
    property real zoomLevel: 1.0
    property real panX: 0.0
    property real panY: 0.0

    signal nodeClicked(int nodeId)

    readonly property var clusterPalette: [
        "#3B82F6", "#10B981", "#8B5CF6", "#F59E0B",
        "#EC4899", "#06B6D4", "#EF4444", "#84CC16"
    ]

    function colorForCluster(cid) {
        var idx = Math.abs(Number(cid || 0)) % clusterPalette.length
        return clusterPalette[idx]
    }

    function resetView() {
        zoomLevel = 1.0
        panX = 0.0
        panY = 0.0
        selectedCluster = -1
        scatterCanvas.requestPaint()
    }

    onVisDataChanged: {
        hoveredPoint = null
        scatterCanvas.requestPaint()
    }
    onSelectedClusterChanged: scatterCanvas.requestPaint()
    onZoomLevelChanged: scatterCanvas.requestPaint()
    onPanXChanged: scatterCanvas.requestPaint()
    onPanYChanged: scatterCanvas.requestPaint()

    Connections {
        target: Theme
        function onIsDarkChanged() { scatterCanvas.requestPaint() }
        function onAccentChanged() { scatterCanvas.requestPaint() }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        // Cluster Legend & Zoom Controls
        RowLayout {
            Layout.fillWidth: true
            spacing: 8

            Flickable {
                Layout.fillWidth: true
                implicitHeight: 28
                contentWidth: legendRow.implicitWidth
                contentHeight: 28
                clip: true

                Row {
                    id: legendRow
                    spacing: 6
                    anchors.verticalCenter: parent.verticalCenter

                    Rectangle {
                        height: 24
                        radius: 12
                        implicitWidth: allLbl.implicitWidth + 16
                        color: root.selectedCluster === -1 ? Theme.accent : Theme.glassSubtle
                        border.width: 1
                        border.color: root.selectedCluster === -1 ? Theme.accent : Theme.hairline
                        Text {
                            id: allLbl
                            anchors.centerIn: parent
                            text: "全部簇 (" + (root.visData && root.visData.points ? root.visData.points.length : 0) + ")"
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                            color: root.selectedCluster === -1 ? "#FFFFFF" : Theme.textSecondary
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.selectedCluster = -1
                        }
                    }

                    Repeater {
                        model: root.visData && root.visData.centers ? root.visData.centers : []
                        delegate: Rectangle {
                            height: 24
                            radius: 12
                            property bool active: root.selectedCluster === modelData.cluster_id
                            property string colHex: root.colorForCluster(modelData.cluster_id)
                            implicitWidth: cRow.implicitWidth + 14
                            color: active ? colHex : Theme.glassSubtle
                            border.width: 1
                            border.color: active ? colHex : Theme.hairline
                            Row {
                                id: cRow
                                anchors.centerIn: parent
                                spacing: 5
                                Rectangle {
                                    width: 7; height: 7; radius: 3.5
                                    anchors.verticalCenter: parent.verticalCenter
                                    color: active ? "#FFFFFF" : colHex
                                }
                                Text {
                                    text: (modelData.label || ("Cluster #" + modelData.cluster_id)) + " · " + modelData.size
                                    font.pixelSize: 11
                                    color: active ? "#FFFFFF" : Theme.textPrimary
                                }
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.selectedCluster = active ? -1 : modelData.cluster_id
                            }
                        }
                    }
                }
            }

            SoftButton {
                text: "−"
                variant: "secondary"
                fontSize: 12
                horizontalPadding: 8
                verticalPadding: 2
                onClicked: root.zoomLevel = Math.max(0.5, root.zoomLevel / 1.25)
            }
            SoftButton {
                text: "+"
                variant: "secondary"
                fontSize: 12
                horizontalPadding: 8
                verticalPadding: 2
                onClicked: root.zoomLevel = Math.min(5.0, root.zoomLevel * 1.25)
            }
            SoftButton {
                text: "重置视角"
                variant: "secondary"
                fontSize: 11
                horizontalPadding: 10
                verticalPadding: 2
                onClicked: root.resetView()
            }
        }

        // Main Interactive PCA Canvas
        Rectangle {
            id: plotFrame
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: 14
            clip: true
            color: Theme.isDark ? Qt.rgba(0.07, 0.09, 0.14, 0.62) : Qt.rgba(0.96, 0.98, 1.0, 0.68)
            border.width: 1
            border.color: Theme.hairline

            Canvas {
                id: scatterCanvas
                anchors.fill: parent
                antialiasing: true

                property var screenPoints: []

                function computeBounds() {
                    var minX = 1e9, maxX = -1e9, minY = 1e9, maxY = -1e9
                    var hasAny = false
                    function eat(x, y) {
                        if (!isFinite(x) || !isFinite(y)) return
                        hasAny = true
                        if (x < minX) minX = x
                        if (x > maxX) maxX = x
                        if (y < minY) minY = y
                        if (y > maxY) maxY = y
                    }
                    if (root.visData) {
                        var pts = root.visData.points || []
                        for (var i = 0; i < pts.length; i++) eat(pts[i].x, pts[i].y)
                        var ctrs = root.visData.centers || []
                        for (var c = 0; c < ctrs.length; c++) eat(ctrs[c].x, ctrs[c].y)
                        if (root.visData.query_projection && root.visData.query_projection.length === 2) {
                            eat(root.visData.query_projection[0], root.visData.query_projection[1])
                        }
                    }
                    if (!hasAny) return { minX: -1, maxX: 1, minY: -1, maxY: 1 }
                    var spanX = Math.max(0.05, maxX - minX)
                    var spanY = Math.max(0.05, maxY - minY)
                    return {
                        minX: minX - spanX * 0.12,
                        maxX: maxX + spanX * 0.12,
                        minY: minY - spanY * 0.12,
                        maxY: maxY + spanY * 0.12
                    }
                }

                function toScreen(x, y, bounds) {
                    var pad = 34
                    var w = Math.max(10, width - pad * 2)
                    var h = Math.max(10, height - pad * 2)
                    var nx = (x - bounds.minX) / Math.max(1e-6, bounds.maxX - bounds.minX)
                    var ny = 1.0 - (y - bounds.minY) / Math.max(1e-6, bounds.maxY - bounds.minY)
                    var cx = pad + nx * w
                    var cy = pad + ny * h
                    var mx = width / 2.0
                    var my = height / 2.0
                    return {
                        x: mx + (cx - mx) * root.zoomLevel + root.panX,
                        y: my + (cy - my) * root.zoomLevel + root.panY
                    }
                }

                onPaint: {
                    var ctx = getContext("2d")
                    ctx.reset()
                    screenPoints = []

                    // Subtle grid
                    ctx.strokeStyle = Theme.isDark ? "rgba(255,255,255,0.06)" : "rgba(15,23,42,0.06)"
                    ctx.lineWidth = 1
                    var step = 48
                    for (var gx = step; gx < width; gx += step) {
                        ctx.beginPath(); ctx.moveTo(gx, 0); ctx.lineTo(gx, height); ctx.stroke()
                    }
                    for (var gy = step; gy < height; gy += step) {
                        ctx.beginPath(); ctx.moveTo(0, gy); ctx.lineTo(width, gy); ctx.stroke()
                    }

                    if (!root.visData || !root.visData.points || root.visData.points.length === 0) {
                        return
                    }

                    var bounds = computeBounds()
                    var pts = root.visData.points
                    var centers = root.visData.centers || []
                    var hitSet = ({})
                    var hits = root.visData.hit_ids || []
                    for (var hi = 0; hi < hits.length; hi++) hitSet[hits[hi]] = true
                    var probedSet = ({})
                    var probed = root.visData.probed_clusters || []
                    for (var pi = 0; pi < probed.length; pi++) probedSet[probed[pi]] = true

                    // Map point id -> screen pos for edge drawing
                    var posById = ({})
                    var computed = []
                    for (var i = 0; i < pts.length; i++) {
                        var p = pts[i]
                        var sp = toScreen(p.x, p.y, bounds)
                        posById[p.id] = sp
                        computed.push({ pt: p, sx: sp.x, sy: sp.y })
                    }
                    screenPoints = computed

                    // 1. Draw 1-hop association edges if present
                    var edges = root.visData.association_edges || []
                    if (edges.length > 0) {
                        ctx.strokeStyle = Theme.isDark ? "rgba(96,165,250,0.45)" : "rgba(37,99,235,0.38)"
                        ctx.lineWidth = 1.5
                        for (var ei = 0; ei < edges.length; ei++) {
                            var a = posById[edges[ei][0]]
                            var b = posById[edges[ei][1]]
                            if (a && b) {
                                ctx.beginPath()
                                ctx.moveTo(a.x, a.y)
                                ctx.lineTo(b.x, b.y)
                                ctx.stroke()
                            }
                        }
                    }

                    // 2. Draw cluster centroid soft halos
                    for (var ci = 0; ci < centers.length; ci++) {
                        var ctr = centers[ci]
                        if (root.selectedCluster !== -1 && root.selectedCluster !== ctr.cluster_id) continue
                        var cp = toScreen(ctr.x, ctr.y, bounds)
                        var isProbed = !!probedSet[ctr.cluster_id]
                        var cHex = root.colorForCluster(ctr.cluster_id)
                        ctx.save()
                        ctx.globalAlpha = isProbed ? 0.24 : 0.11
                        ctx.fillStyle = cHex
                        ctx.beginPath()
                        ctx.arc(cp.x, cp.y, isProbed ? 34 : 24, 0, Math.PI * 2)
                        ctx.fill()
                        ctx.restore()
                    }

                    // 3. Draw memory node dots
                    for (var j = 0; j < computed.length; j++) {
                        var item = computed[j]
                        var pt = item.pt
                        var dimmed = (root.selectedCluster !== -1 && root.selectedCluster !== pt.cluster_id)
                        var isHit = !!hitSet[pt.id]
                        var isHover = root.hoveredPoint && root.hoveredPoint.id === pt.id
                        var col = root.colorForCluster(pt.cluster_id)
                        var r = Math.min(9.5, 4.8 + Math.sqrt(Number(pt.hit_count || 0)) * 1.1)
                        if (isHit) r += 2.2
                        if (isHover) r += 2.0

                        ctx.save()
                        ctx.globalAlpha = dimmed ? 0.16 : 0.92
                        ctx.fillStyle = col
                        ctx.beginPath()
                        ctx.arc(item.sx, item.sy, r, 0, Math.PI * 2)
                        ctx.fill()

                        if (isHit || isHover) {
                            ctx.strokeStyle = Theme.isDark ? "#FFFFFF" : "#0F172A"
                            ctx.lineWidth = isHit ? 2.2 : 1.6
                            ctx.stroke()
                        }
                        ctx.restore()
                    }

                    // 4. Draw cluster centroid diamonds + labels
                    for (var ck = 0; ck < centers.length; ck++) {
                        var cObj = centers[ck]
                        if (root.selectedCluster !== -1 && root.selectedCluster !== cObj.cluster_id) continue
                        var cPos = toScreen(cObj.x, cObj.y, bounds)
                        var cCol = root.colorForCluster(cObj.cluster_id)
                        ctx.save()
                        ctx.fillStyle = cCol
                        ctx.strokeStyle = Theme.isDark ? "#0F172A" : "#FFFFFF"
                        ctx.lineWidth = 1.8
                        ctx.beginPath()
                        ctx.moveTo(cPos.x, cPos.y - 6)
                        ctx.lineTo(cPos.x + 6, cPos.y)
                        ctx.lineTo(cPos.x, cPos.y + 6)
                        ctx.lineTo(cPos.x - 6, cPos.y)
                        ctx.closePath()
                        ctx.fill()
                        ctx.stroke()

                        ctx.font = "600 11px 'Segoe UI', 'Microsoft YaHei UI', sans-serif"
                        ctx.fillStyle = Theme.isDark ? "#E2E8F0" : "#1E293B"
                        ctx.fillText(cObj.label || ("#" + cObj.cluster_id), cPos.x + 9, cPos.y + 4)
                        ctx.restore()
                    }

                    // 5. Draw last Playground query projection star
                    if (root.visData.query_projection && root.visData.query_projection.length === 2) {
                        var qp = toScreen(root.visData.query_projection[0], root.visData.query_projection[1], bounds)
                        ctx.save()
                        ctx.fillStyle = "#F59E0B"
                        ctx.strokeStyle = Theme.isDark ? "#0F172A" : "#FFFFFF"
                        ctx.lineWidth = 2.0
                        ctx.beginPath()
                        for (var s = 0; s < 10; s++) {
                            var rad = (s % 2 === 0) ? 10 : 4.5
                            var ang = -Math.PI / 2 + s * Math.PI / 5
                            var px = qp.x + Math.cos(ang) * rad
                            var py = qp.y + Math.sin(ang) * rad
                            if (s === 0) ctx.moveTo(px, py)
                            else ctx.lineTo(px, py)
                        }
                        ctx.closePath()
                        ctx.fill()
                        ctx.stroke()
                        ctx.font = "700 11px 'Segoe UI', 'Microsoft YaHei UI', sans-serif"
                        ctx.fillStyle = "#F59E0B"
                        ctx.fillText("Query", qp.x + 12, qp.y + 4)
                        ctx.restore()
                    }
                }
            }

            MouseArea {
                id: plotMouse
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton
                property bool dragging: false
                property real lastX: 0
                property real lastY: 0
                property real pressX: 0
                property real pressY: 0

                function hitTest(mx, my) {
                    var best = null
                    var bestD2 = 16 * 16
                    var pts = scatterCanvas.screenPoints || []
                    for (var i = 0; i < pts.length; i++) {
                        var p = pts[i]
                        if (root.selectedCluster !== -1 && root.selectedCluster !== p.pt.cluster_id) continue
                        var dx = p.sx - mx
                        var dy = p.sy - my
                        var d2 = dx * dx + dy * dy
                        if (d2 < bestD2) {
                            bestD2 = d2
                            best = p
                        }
                    }
                    return best
                }

                onPressed: function(mouse) {
                    dragging = true
                    lastX = mouse.x
                    lastY = mouse.y
                    pressX = mouse.x
                    pressY = mouse.y
                }
                onPositionChanged: function(mouse) {
                    if (dragging) {
                        root.panX += (mouse.x - lastX)
                        root.panY += (mouse.y - lastY)
                        lastX = mouse.x
                        lastY = mouse.y
                    } else {
                        var hit = hitTest(mouse.x, mouse.y)
                        var nextPt = hit ? hit.pt : null
                        var prevId = root.hoveredPoint ? root.hoveredPoint.id : -1
                        var nextId = nextPt ? nextPt.id : -1
                        if (prevId !== nextId) {
                            root.hoveredPoint = nextPt
                            scatterCanvas.requestPaint()
                        }
                    }
                }
                onReleased: function(mouse) {
                    var moved = Math.hypot(mouse.x - pressX, mouse.y - pressY)
                    dragging = false
                    if (moved < 5) {
                        var hit = hitTest(mouse.x, mouse.y)
                        if (hit) {
                            root.nodeClicked(hit.pt.id)
                        }
                    }
                }
                onWheel: function(wheel) {
                    var factor = wheel.angleDelta.y > 0 ? 1.15 : (1.0 / 1.15)
                    root.zoomLevel = Math.max(0.5, Math.min(5.0, root.zoomLevel * factor))
                }
            }

            // Empty placeholder
            Text {
                anchors.centerIn: parent
                visible: !root.visData || !root.visData.points || root.visData.points.length === 0
                text: "当前库尚无向量节点，新增记录或点击「重建索引」后即可查看 2D PCA 聚类分布"
                font.pixelSize: 12
                color: Theme.textMuted
            }

            // Floating hover tooltip
            Rectangle {
                visible: root.hoveredPoint !== null
                anchors.left: parent.left
                anchors.bottom: parent.bottom
                anchors.margins: 12
                radius: 10
                color: Theme.modalSurface
                border.width: 1
                border.color: Theme.hairline
                width: Math.min(380, tipCol.implicitWidth + 22)
                height: tipCol.implicitHeight + 16

                ColumnLayout {
                    id: tipCol
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 3
                    Text {
                        text: root.hoveredPoint
                            ? ("#" + root.hoveredPoint.id + " · 簇 #" + root.hoveredPoint.cluster_id
                               + " · 命中 " + root.hoveredPoint.hit_count
                               + " · 有效性 " + (root.hoveredPoint.effectiveness_pct !== null && root.hoveredPoint.effectiveness_pct !== undefined
                                   ? (Number(root.hoveredPoint.effectiveness_pct).toFixed(0) + "%") : "—"))
                            : ""
                        font.pixelSize: 10
                        font.weight: Font.DemiBold
                        color: Theme.accent
                    }
                    Text {
                        text: root.hoveredPoint ? (root.hoveredPoint.summary || "") : ""
                        font.pixelSize: 11
                        color: Theme.textPrimary
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                        Layout.fillWidth: true
                    }
                    Text {
                        text: "点击节点打开完整详情与修改历史"
                        font.pixelSize: 10
                        color: Theme.textMuted
                    }
                }
            }
        }
    }
}
