import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import AgentManage

FrostedModal {
    id: root
    modalWidth: 730
    modalHeight: 690
    cornerRadius: 20

    readonly property bool allAdvancedEnabled: Theme.framelessWindow && Theme.roundedWindow && Theme.liquidGlass

    function toggleAllAdvanced(enable) {
        Core.framelessWindow = enable
        Core.roundedWindow = true
        Core.liquidGlass = enable
    }

    function resetDefaults() {
        Core.accentPreset = "cobalt"
        Core.currentTheme = "light"
        Core.backgroundTheme = "aurora"
        Core.framelessWindow = false
        Core.roundedWindow = true
        Core.liquidGlass = false
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 20
        spacing: 14

        // Modal Header
        RowLayout {
            Layout.fillWidth: true
            spacing: 10

            Rectangle {
                width: 34
                height: 34
                radius: 10
                color: Theme.accentSoft
                border.width: 1
                border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.28)
                Behavior on color { ColorAnimation { duration: 240 } }

                IconGlyph {
                    anchors.centerIn: parent
                    name: "palette"
                    size: 18
                    color: Theme.accent
                    Behavior on color { ColorAnimation { duration: 240 } }
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Text {
                    text: "个性化与高级视效"
                    font.pixelSize: 16
                    font.bold: true
                    color: Theme.textPrimary
                }
                Text {
                    text: "更改实时生效并自动保存 · 支持主题色过渡、多场景背景、无边框圆角与液态玻璃材质"
                    font.pixelSize: 11
                    color: Theme.textSecondary
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
            }

            SoftButton {
                text: "恢复默认"
                variant: "ghost"
                fontSize: 11
                horizontalPadding: 10
                onClicked: root.resetDefaults()
            }

            IconButton {
                iconName: "close"
                tooltip: "关闭"
                variant: "secondary"
                circular: Theme.liquidGlass
                onClicked: root.dismissRequested()
            }
        }

        Rectangle { Layout.fillWidth: true; height: 1; color: Theme.hairline }

        // Scrollable Personalization Content
        Flickable {
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: width
            contentHeight: settingsCol.implicitHeight + 8
            clip: true
            boundsBehavior: Flickable.StopAtBounds

            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

            ColumnLayout {
                id: settingsCol
                width: parent.width - 4
                spacing: 13

                // --------------------------------------------------------
                // 1. Accent Color Presets
                // --------------------------------------------------------
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 9

                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            text: "主题色"
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                            color: Theme.textPrimary
                        }
                        Rectangle {
                            radius: 999
                            color: Theme.accentSoft
                            implicitWidth: curAccentTxt.implicitWidth + 14
                            implicitHeight: 20
                            Behavior on color { ColorAnimation { duration: 240 } }
                            Text {
                                id: curAccentTxt
                                anchors.centerIn: parent
                                text: Theme.currentAccentMeta().name
                                font.pixelSize: 10
                                font.weight: Font.DemiBold
                                color: Theme.accent
                                Behavior on color { ColorAnimation { duration: 240 } }
                            }
                        }
                        Item { Layout.fillWidth: true }
                        Text {
                            text: "按钮、选中高亮与指示条同步平滑过渡"
                            font.pixelSize: 11
                            color: Theme.textMuted
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8

                        Repeater {
                            model: Theme.accentPresets
                            delegate: Rectangle {
                                id: swatchTile
                                property bool isSel: Theme.accentPreset === modelData.id
                                Layout.fillWidth: true
                                implicitHeight: 56
                                radius: 12
                                color: isSel ? Theme.accentSoft : (swMouse.containsMouse ? Theme.glassElevated : Theme.glassSubtle)
                                border.width: isSel ? 1.5 : 1
                                border.color: isSel ? Theme.accent : Theme.hairline
                                scale: swMouse.pressed ? 0.95 : (swMouse.containsMouse ? 1.02 : 1.0)
                                Behavior on color { ColorAnimation { duration: 200 } }
                                Behavior on border.color { ColorAnimation { duration: 200 } }
                                Behavior on scale { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }

                                LiquidGlassOverlay {
                                    cornerRadius: 12
                                    active: Theme.liquidGlass
                                    hovered: swMouse.containsMouse
                                    tinted: swatchTile.isSel
                                    intensity: 0.78
                                }

                                ColumnLayout {
                                    anchors.centerIn: parent
                                    spacing: 5

                                    Rectangle {
                                        Layout.alignment: Qt.AlignHCenter
                                        width: 26
                                        height: 26
                                        radius: 13
                                        gradient: Gradient {
                                            orientation: Gradient.Horizontal
                                            GradientStop { position: 0.0; color: Theme.isDark ? modelData.dark : modelData.light }
                                            GradientStop { position: 1.0; color: Theme.isDark ? modelData.darkSec : modelData.lightSec }
                                        }
                                        border.width: swatchTile.isSel ? 2 : 1
                                        border.color: swatchTile.isSel ? "#FFFFFF" : Qt.rgba(1, 1, 1, 0.35)
                                        scale: swatchTile.isSel ? 1.08 : 1.0
                                        Behavior on scale { NumberAnimation { duration: 180; easing.type: Easing.OutBack; easing.overshoot: 1.4 } }

                                        IconGlyph {
                                            anchors.centerIn: parent
                                            visible: swatchTile.isSel
                                            name: "check"
                                            size: 13
                                            color: "#FFFFFF"
                                        }
                                    }

                                    Text {
                                        Layout.alignment: Qt.AlignHCenter
                                        text: modelData.name
                                        font.pixelSize: 11
                                        font.weight: swatchTile.isSel ? Font.DemiBold : Font.Normal
                                        color: swatchTile.isSel ? Theme.accent : Theme.textSecondary
                                        Behavior on color { ColorAnimation { duration: 200 } }
                                    }
                                }

                                MouseArea {
                                    id: swMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.accentPreset = modelData.id
                                }
                            }
                        }
                    }
                }

                // --------------------------------------------------------
                // 2. Light / Dark Mode Switcher
                // --------------------------------------------------------
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 9

                    Text {
                        text: "外观模式"
                        font.pixelSize: 13
                        font.weight: Font.DemiBold
                        color: Theme.textPrimary
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10

                        Repeater {
                            model: [
                                { id: "light", title: "晴空浅色", desc: "通透明亮 · 日间高对比度阅读", icon: "sun", bg: "#EEF3FB", card: "#FFFFFF", txt: "#0F172A" },
                                { id: "dark", title: "深空暗色", desc: "深邃护眼 · 极光折射与夜间专注", icon: "moon", bg: "#0B101A", card: "#1A2233", txt: "#F1F5F9" }
                            ]
                            delegate: Rectangle {
                                id: modeCard
                                property bool isSel: (modelData.id === "dark") === Theme.isDark
                                Layout.fillWidth: true
                                implicitHeight: 60
                                radius: 13
                                color: isSel ? Theme.accentSoft : (modeMouse.containsMouse ? Theme.glassElevated : Theme.glassSubtle)
                                border.width: isSel ? 1.5 : 1
                                border.color: isSel ? Theme.accent : Theme.hairline
                                scale: modeMouse.pressed ? 0.98 : 1.0
                                Behavior on color { ColorAnimation { duration: 200 } }
                                Behavior on border.color { ColorAnimation { duration: 200 } }
                                Behavior on scale { NumberAnimation { duration: 95; easing.type: Easing.OutCubic } }

                                LiquidGlassOverlay {
                                    cornerRadius: 13
                                    active: Theme.liquidGlass
                                    hovered: modeMouse.containsMouse
                                    tinted: modeCard.isSel
                                    intensity: 0.78
                                }

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: 12
                                    spacing: 12

                                    // Mini window preview
                                    Rectangle {
                                        width: 58
                                        height: 40
                                        radius: 8
                                        color: modelData.bg
                                        border.width: 1
                                        border.color: modelData.id === "dark" ? Qt.rgba(1, 1, 1, 0.14) : Qt.rgba(0, 0, 0, 0.10)
                                        clip: true

                                        Rectangle {
                                            x: 4; y: 4; width: 13; height: 32; radius: 4
                                            color: modelData.card
                                        }
                                        Rectangle {
                                            x: 20; y: 4; width: 34; height: 9; radius: 3
                                            color: modelData.card
                                            Rectangle {
                                                width: 12; height: 4; radius: 2
                                                anchors.right: parent.right; anchors.rightMargin: 3
                                                anchors.verticalCenter: parent.verticalCenter
                                                color: Theme.accent
                                            }
                                        }
                                        Rectangle {
                                            x: 20; y: 16; width: 34; height: 20; radius: 4
                                            color: modelData.card
                                        }
                                    }

                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 2
                                        RowLayout {
                                            spacing: 6
                                            IconGlyph {
                                                name: modelData.icon
                                                size: 14
                                                color: modeCard.isSel ? Theme.accent : Theme.textSecondary
                                            }
                                            Text {
                                                text: modelData.title
                                                font.pixelSize: 13
                                                font.weight: Font.DemiBold
                                                color: Theme.textPrimary
                                            }
                                        }
                                        Text {
                                            text: modelData.desc
                                            font.pixelSize: 11
                                            color: Theme.textSecondary
                                            elide: Text.ElideRight
                                            Layout.fillWidth: true
                                        }
                                    }

                                    Rectangle {
                                        width: 20; height: 20; radius: 10
                                        color: modeCard.isSel ? Theme.accent : "transparent"
                                        border.width: modeCard.isSel ? 0 : 1.5
                                        border.color: Theme.hairline
                                        Behavior on color { ColorAnimation { duration: 180 } }
                                        IconGlyph {
                                            anchors.centerIn: parent
                                            visible: modeCard.isSel
                                            name: "check"
                                            size: 11
                                            color: "#FFFFFF"
                                        }
                                    }
                                }

                                MouseArea {
                                    id: modeMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.currentTheme = modelData.id
                                }
                            }
                        }
                    }
                }

                // --------------------------------------------------------
                // 3. Background Scene Themes
                // --------------------------------------------------------
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 9

                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            text: "背景主题"
                            font.pixelSize: 13
                            font.weight: Font.DemiBold
                            color: Theme.textPrimary
                        }
                        Item { Layout.fillWidth: true }
                        Text {
                            text: "当前：" + Theme.currentBackgroundName()
                            font.pixelSize: 11
                            color: Theme.textMuted
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8

                        Repeater {
                            model: Theme.backgroundThemes
                            delegate: Rectangle {
                                id: bgCard
                                property bool isSel: Theme.backgroundTheme === modelData.id
                                Layout.fillWidth: true
                                implicitHeight: 82
                                radius: 12
                                color: isSel ? Theme.accentSoft : (bgMouse.containsMouse ? Theme.glassElevated : Theme.glassSubtle)
                                border.width: isSel ? 1.5 : 1
                                border.color: isSel ? Theme.accent : Theme.hairline
                                scale: bgMouse.pressed ? 0.96 : 1.0
                                Behavior on color { ColorAnimation { duration: 200 } }
                                Behavior on border.color { ColorAnimation { duration: 200 } }
                                Behavior on scale { NumberAnimation { duration: 95; easing.type: Easing.OutCubic } }

                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.margins: 7
                                    spacing: 6

                                    // Live miniature scene thumbnail
                                    Rectangle {
                                        Layout.fillWidth: true
                                        Layout.fillHeight: true
                                        radius: 8
                                        clip: true
                                        border.width: 1
                                        border.color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.12) : Qt.rgba(0, 0, 0, 0.08)

                                        Canvas {
                                            id: thumbCanvas
                                            anchors.fill: parent
                                            property string tid: modelData.id
                                            property color ac: Theme.accent
                                            property color sc: Theme.accentSecondary
                                            property bool dk: Theme.isDark
                                            onAcChanged: requestPaint()
                                            onScChanged: requestPaint()
                                            onDkChanged: requestPaint()
                                            onWidthChanged: requestPaint()
                                            onHeightChanged: requestPaint()

                                            function rgbaS(c, a) {
                                                return "rgba(" + Math.round(c.r * 255) + "," + Math.round(c.g * 255) + "," + Math.round(c.b * 255) + "," + a.toFixed(2) + ")"
                                            }

                                            onPaint: {
                                                var ctx = getContext("2d")
                                                ctx.reset()
                                                var w = width, h = height
                                                if (w <= 2 || h <= 2) return
                                                ctx.fillStyle = dk ? "#0B1120" : "#ECF2FC"
                                                ctx.fillRect(0, 0, w, h)

                                                if (tid === "aurora") {
                                                    var g1 = ctx.createRadialGradient(w * 0.2, h * 0.25, 0, w * 0.2, h * 0.25, w * 0.55)
                                                    g1.addColorStop(0, rgbaS(ac, 0.72)); g1.addColorStop(1, rgbaS(ac, 0))
                                                    ctx.fillStyle = g1; ctx.fillRect(0, 0, w, h)
                                                    var g2 = ctx.createRadialGradient(w * 0.85, h * 0.8, 0, w * 0.85, h * 0.8, w * 0.55)
                                                    g2.addColorStop(0, rgbaS(sc, 0.68)); g2.addColorStop(1, rgbaS(sc, 0))
                                                    ctx.fillStyle = g2; ctx.fillRect(0, 0, w, h)
                                                } else if (tid === "silk") {
                                                    var sg = ctx.createLinearGradient(0, 0, w, h)
                                                    sg.addColorStop(0, rgbaS(ac, dk ? 0.52 : 0.42))
                                                    sg.addColorStop(0.5, rgbaS(sc, dk ? 0.45 : 0.36))
                                                    sg.addColorStop(1, rgbaS(ac, 0.16))
                                                    ctx.fillStyle = sg; ctx.fillRect(0, 0, w, h)
                                                    ctx.beginPath()
                                                    ctx.moveTo(0, h * 0.72)
                                                    ctx.bezierCurveTo(w * 0.35, h * 0.15, w * 0.65, h * 0.85, w, h * 0.22)
                                                    ctx.strokeStyle = "rgba(255,255,255,0.65)"; ctx.lineWidth = 2.2; ctx.stroke()
                                                    ctx.beginPath()
                                                    ctx.moveTo(0, h * 0.35)
                                                    ctx.bezierCurveTo(w * 0.4, h * 0.8, w * 0.6, h * 0.1, w, h * 0.68)
                                                    ctx.strokeStyle = rgbaS(sc, 0.8); ctx.lineWidth = 3.0; ctx.stroke()
                                                } else if (tid === "prism") {
                                                    ctx.beginPath(); ctx.moveTo(w * 0.1, 0); ctx.lineTo(w * 0.42, 0); ctx.lineTo(w * 0.64, h); ctx.lineTo(w * 0.32, h); ctx.closePath()
                                                    ctx.fillStyle = rgbaS(ac, 0.48); ctx.fill()
                                                    ctx.beginPath(); ctx.moveTo(w * 0.52, 0); ctx.lineTo(w * 0.78, 0); ctx.lineTo(w, h); ctx.lineTo(w * 0.72, h); ctx.closePath()
                                                    ctx.fillStyle = rgbaS(sc, 0.44); ctx.fill()
                                                    ctx.beginPath(); ctx.moveTo(w * 0.1, 0); ctx.lineTo(w * 0.32, h)
                                                    ctx.strokeStyle = "rgba(255,255,255,0.75)"; ctx.lineWidth = 1.2; ctx.stroke()
                                                } else if (tid === "starfield") {
                                                    var hg = ctx.createRadialGradient(w * 0.5, h * 1.1, 2, w * 0.5, h * 1.1, w * 0.75)
                                                    hg.addColorStop(0, rgbaS(ac, 0.72)); hg.addColorStop(1, rgbaS(ac, 0))
                                                    ctx.fillStyle = hg; ctx.fillRect(0, 0, w, h)
                                                    ctx.beginPath(); ctx.arc(w * 0.5, h * 1.05, h * 0.75, Math.PI, Math.PI * 2)
                                                    ctx.strokeStyle = dk ? "rgba(255,255,255,0.28)" : rgbaS(ac, 0.45); ctx.lineWidth = 1; ctx.stroke()
                                                    var pts = [[0.2,0.28],[0.42,0.18],[0.72,0.25],[0.84,0.45],[0.32,0.52],[0.62,0.40]]
                                                    ctx.fillStyle = dk ? "rgba(255,255,255,0.85)" : rgbaS(ac, 0.8)
                                                    for (var k = 0; k < pts.length; k++) {
                                                        ctx.beginPath(); ctx.arc(w * pts[k][0], h * pts[k][1], 1.4, 0, Math.PI * 2); ctx.fill()
                                                    }
                                                } else {
                                                    ctx.fillStyle = dk ? "rgba(255,255,255,0.14)" : "rgba(15,23,42,0.12)"
                                                    for (var gx = 8; gx < w; gx += 12) {
                                                        for (var gy = 8; gy < h; gy += 12) {
                                                            ctx.fillRect(gx, gy, 1.3, 1.3)
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    Text {
                                        Layout.alignment: Qt.AlignHCenter
                                        text: modelData.name
                                        font.pixelSize: 11
                                        font.weight: bgCard.isSel ? Font.DemiBold : Font.Medium
                                        color: bgCard.isSel ? Theme.accent : Theme.textPrimary
                                        Behavior on color { ColorAnimation { duration: 180 } }
                                    }
                                }

                                MouseArea {
                                    id: bgMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.backgroundTheme = modelData.id
                                }
                            }
                        }
                    }
                }

                // --------------------------------------------------------
                // 4. Advanced Visual Effects (Frameless + Rounded + Liquid Glass)
                // --------------------------------------------------------
                GlassCard {
                    Layout.fillWidth: true
                    implicitHeight: advCol.implicitHeight + 24
                    cornerRadius: 14
                    customFill: Theme.glassSubtle

                    ColumnLayout {
                        id: advCol
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 12

                        // Master Header + Live Liquid Glass Orb Showcase
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12

                            Rectangle {
                                width: 32; height: 32; radius: 10
                                color: Theme.accentSoft
                                IconGlyph {
                                    anchors.centerIn: parent
                                    name: "sparkle"
                                    size: 16
                                    color: Theme.accent
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                Text {
                                    text: "高级视效"
                                    font.pixelSize: 14
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                                Text {
                                    text: "无边框沉浸式窗口、高精度圆角遮罩与 Apple 风格液态玻璃折射材质"
                                    font.pixelSize: 11
                                    color: Theme.textSecondary
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }

                            // Mini Liquid Glass Orb Preview Trio (echoes user reference visual!)
                            Rectangle {
                                width: 116
                                height: 38
                                radius: 12
                                clip: true
                                gradient: Gradient {
                                    orientation: Gradient.Horizontal
                                    GradientStop { position: 0.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.72) }
                                    GradientStop { position: 0.55; color: Qt.rgba(Theme.accentViolet.r, Theme.accentViolet.g, Theme.accentViolet.b, 0.65) }
                                    GradientStop { position: 1.0; color: Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, 0.72) }
                                }
                                RowLayout {
                                    anchors.centerIn: parent
                                    spacing: 6
                                    Repeater {
                                        model: [22, 28, 22]
                                        delegate: Rectangle {
                                            width: modelData
                                            height: modelData
                                            radius: modelData / 2
                                            color: Qt.rgba(1, 1, 1, Theme.liquidGlass ? 0.24 : 0.16)
                                            LiquidGlassOverlay {
                                                cornerRadius: parent.radius
                                                active: true
                                                intensity: Theme.liquidGlass ? 1.0 : 0.45
                                            }
                                            IconGlyph {
                                                anchors.centerIn: parent
                                                name: index === 1 ? "droplet" : (index === 0 ? "sparkle" : "windowFrame")
                                                size: index === 1 ? 12 : 10
                                                color: "#FFFFFF"
                                            }
                                        }
                                    }
                                }
                            }

                            RowLayout {
                                spacing: 8
                                Text {
                                    text: "一键全开"
                                    font.pixelSize: 11
                                    font.weight: Font.DemiBold
                                    color: root.allAdvancedEnabled ? Theme.accent : Theme.textSecondary
                                }
                                SoftSwitch {
                                    checked: root.allAdvancedEnabled
                                    onToggled: function(v) { root.toggleAllAdvanced(v) }
                                }
                            }
                        }

                        Rectangle { Layout.fillWidth: true; height: 1; color: Theme.hairline }

                        // Sub-option 1: Frameless Window + Built-in Controls
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10
                            IconGlyph { name: "windowFrame"; size: 15; color: Theme.framelessWindow ? Theme.accent : Theme.textSecondary }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 1
                                Text {
                                    text: "无边框沉浸窗口（内置窗口控制）"
                                    font.pixelSize: 12
                                    font.weight: Font.DemiBold
                                    color: Theme.textPrimary
                                }
                                Text {
                                    text: "移除原生窗口边框与标题栏，将最小化、最大化与关闭融入顶部栏右侧，支持拖拽与边缘缩放"
                                    font.pixelSize: 11
                                    color: Theme.textSecondary
                                    wrapMode: Text.WordWrap
                                    Layout.fillWidth: true
                                }
                            }
                            SoftSwitch {
                                checked: Theme.framelessWindow
                                onToggled: function(v) { Core.framelessWindow = v }
                            }
                        }

                        // Sub-option 2: Rounded Window Shell Mask
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10
                            IconGlyph { name: "skills"; size: 15; color: Theme.roundedWindow ? Theme.accent : Theme.textSecondary }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 1
                                Text {
                                    text: "窗口高精度圆角遮罩"
                                    font.pixelSize: 12
                                    font.weight: Font.DemiBold
                                    color: Theme.textPrimary
                                }
                                Text {
                                    text: Theme.framelessWindow
                                        ? "已启用 18px 抗锯齿圆角遮罩与悬浮投影（全屏/最大化时自动直角贴边）"
                                        : "开启无边框模式后生效 18px 圆角遮罩；原生模式下控制 Win11 窗口圆角"
                                    font.pixelSize: 11
                                    color: Theme.textSecondary
                                    wrapMode: Text.WordWrap
                                    Layout.fillWidth: true
                                }
                            }
                            SoftSwitch {
                                checked: Theme.roundedWindow
                                onToggled: function(v) { Core.roundedWindow = v }
                            }
                        }

                        // Sub-option 3: Liquid Glass Material
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10
                            IconGlyph { name: "droplet"; size: 15; color: Theme.liquidGlass ? Theme.accent : Theme.textSecondary }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 1
                                Text {
                                    text: "液态玻璃材质 (Liquid Glass)"
                                    font.pixelSize: 12
                                    font.weight: Font.DemiBold
                                    color: Theme.textPrimary
                                }
                                Text {
                                    text: "将侧边栏、顶栏、卡片、按钮、开关与浮窗升级为高通透液态玻璃，带双向菲涅尔高光描边与实时背景透镜折射"
                                    font.pixelSize: 11
                                    color: Theme.textSecondary
                                    wrapMode: Text.WordWrap
                                    Layout.fillWidth: true
                                }
                            }
                            SoftSwitch {
                                checked: Theme.liquidGlass
                                onToggled: function(v) { Core.liquidGlass = v }
                            }
                        }
                    }
                }
            }
        }
    }
}
