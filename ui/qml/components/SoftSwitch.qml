import QtQuick
import AgentManage

Item {
    id: root
    property bool checked: false
    property bool enabled: true
    signal toggled(bool nextValue)

    // Normalized animation drivers (controlled cleanly by on/off States & asymmetric Transitions)
    property real slideProgress: checked ? 1.0 : 0.0
    property real onGlow: checked ? 1.0 : 0.0
    property real railGlow: checked ? 1.0 : 0.0
    property real thumbRingGlow: checked ? 1.0 : 0.0

    implicitWidth: Theme.liquidGlass ? 56 : 48
    implicitHeight: Theme.liquidGlass ? 26 : 24
    Behavior on implicitWidth { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
    Behavior on implicitHeight { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
    opacity: enabled ? 1.0 : 0.45

    state: root.checked ? "on" : "off"
    states: [
        State {
            name: "off"
            PropertyChanges {
                root.slideProgress: 0.0
                root.onGlow: 0.0
                root.railGlow: 0.0
                root.thumbRingGlow: 0.0
            }
        },
        State {
            name: "on"
            PropertyChanges {
                root.slideProgress: 1.0
                root.onGlow: 1.0
                root.railGlow: 1.0
                root.thumbRingGlow: 1.0
            }
        }
    ]

    transitions: [
        // Closing (ON -> OFF): droplet glides onto left "ON" first while ON stays lit, then ON gradually dims & extinguishes underneath the lens!
        Transition {
            from: "on"
            to: "off"
            ParallelAnimation {
                NumberAnimation {
                    target: root
                    property: "slideProgress"
                    duration: 280
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: [0.22, 1.06, 0.32, 1.0, 1.0, 1.0]
                }
                // Fade the thumb's accent hollow ring smoothly as the droplet leaves the right side so it never collides with "ON"
                NumberAnimation {
                    target: root
                    property: "thumbRingGlow"
                    duration: 130
                    easing.type: Easing.OutCubic
                }
                // Hold "ON" lit while the droplet slides over it, then gradually extinguish underneath the settled droplet!
                SequentialAnimation {
                    PauseAnimation { duration: 170 }
                    NumberAnimation {
                        target: root
                        property: "onGlow"
                        duration: 380
                        easing.type: Easing.InOutQuad
                    }
                }
                SequentialAnimation {
                    PauseAnimation { duration: 110 }
                    NumberAnimation {
                        target: root
                        property: "railGlow"
                        duration: 340
                        easing.type: Easing.InOutCubic
                    }
                }
            }
        },
        // Opening (OFF -> ON): droplet glides from left to right; "ON" smoothly illuminates as uncovered, and right hollow circle lights up!
        Transition {
            from: "off"
            to: "on"
            ParallelAnimation {
                NumberAnimation {
                    target: root
                    property: "slideProgress"
                    duration: 280
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: [0.22, 1.06, 0.32, 1.0, 1.0, 1.0]
                }
                SequentialAnimation {
                    PauseAnimation { duration: 100 }
                    NumberAnimation {
                        target: root
                        property: "thumbRingGlow"
                        duration: 210
                        easing.type: Easing.OutBack
                        easing.overshoot: 1.25
                    }
                }
                SequentialAnimation {
                    PauseAnimation { duration: 90 }
                    NumberAnimation {
                        target: root
                        property: "onGlow"
                        duration: 260
                        easing.type: Easing.OutCubic
                    }
                }
                NumberAnimation {
                    target: root
                    property: "railGlow"
                    duration: 260
                    easing.type: Easing.OutCubic
                }
            }
        }
    ]

    // Track visual layer (white base in light mode / adaptive deep glass in dark mode + Theme.accent graphics)
    Item {
        id: trackLayer
        anchors.fill: parent

        Rectangle {
            id: trackBg
            anchors.fill: parent
            radius: height / 2
            color: {
                if (Theme.isDark) {
                    return root.checked
                        ? Qt.rgba(0.11, 0.15, 0.24, 0.94)
                        : Qt.rgba(0.08, 0.11, 0.18, 0.82)
                }
                return root.checked
                    ? Qt.rgba(1.0, 1.0, 1.0, 0.96)
                    : Qt.rgba(0.95, 0.97, 1.0, 0.88)
            }
            border.width: root.checked ? 1.3 : 1.0
            border.color: root.checked
                ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Theme.isDark ? 0.72 : 0.48)
                : (Theme.isDark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(0.10, 0.16, 0.28, 0.14))
            Behavior on color { ColorAnimation { duration: 260; easing.type: Easing.OutCubic } }
            Behavior on border.color { ColorAnimation { duration: 260; easing.type: Easing.OutCubic } }

            // Theme-accent luminous rail running under ON into the left meniscus of the droplet
            Rectangle {
                height: 6
                radius: 3
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: parent.left
                anchors.leftMargin: 5
                width: root.railGlow * Math.max(0, parent.width - (Theme.liquidGlass ? 26 : 22))
                opacity: root.railGlow * (Theme.isDark ? 0.34 : 0.24)
                color: Theme.accent
                Behavior on color { ColorAnimation { duration: 260 } }
            }

            // Crisp Theme-accent "ON" badge on left side — stays lit as droplet slides onto it, then gradually extinguishes!
            Text {
                id: onText
                anchors.verticalCenter: parent.verticalCenter
                x: Math.round((Theme.liquidGlass ? 15.5 : 13.0) - width / 2)
                text: "ON"
                font.pixelSize: 8
                font.bold: true
                font.letterSpacing: 0.4
                color: Qt.rgba(
                    Theme.textMuted.r + (Theme.accent.r - Theme.textMuted.r) * root.onGlow,
                    Theme.textMuted.g + (Theme.accent.g - Theme.textMuted.g) * root.onGlow,
                    Theme.textMuted.b + (Theme.accent.b - Theme.textMuted.b) * root.onGlow,
                    1.0
                )
                opacity: root.onGlow
                scale: 0.90 + 0.10 * root.onGlow
            }

            // Calm neutral hollow ring revealed on right side when OFF (fades out before glass droplet arrives so zero lens distortion)
            Rectangle {
                id: offRightRing
                width: 8
                height: 8
                radius: 4
                anchors.verticalCenter: parent.verticalCenter
                x: Math.round(parent.width - (Theme.liquidGlass ? 15 : 12) - width / 2)
                color: "transparent"
                border.width: 1.5
                border.color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.38) : Qt.rgba(0.32, 0.38, 0.50, 0.42)
                opacity: Math.max(0.0, 1.0 - root.slideProgress * 1.4) * 0.88
            }
        }
    }

    // Offscreen live capture of trackLayer for GPU optical refraction
    ShaderEffectSource {
        id: trackSource
        sourceItem: trackLayer
        live: Theme.liquidGlass && root.visible
        hideSource: false
        visible: false
    }

    Connections {
        target: Theme
        function onSceneRevisionChanged() {
            if (trackSource.live) trackSource.scheduleUpdate()
        }
    }

    // Standard non-Liquid-Glass thumb (clean sculpted pill with hollow circle glyph)
    Rectangle {
        visible: !Theme.liquidGlass
        width: (switchMouse.pressed && root.enabled) ? 22 : 18
        height: 18
        radius: 9
        y: (parent.height - height) / 2
        x: 3 + root.slideProgress * Math.max(0, parent.width - width - 6)
        color: root.checked ? Theme.accent : (Theme.isDark ? "#475569" : "#CBD5E1")
        border.width: 1.5
        border.color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.22) : "#FFFFFF"
        Behavior on width { NumberAnimation { duration: 110; easing.type: Easing.OutCubic } }
        Behavior on color { ColorAnimation { duration: 240 } }

        Rectangle {
            width: 7.5
            height: 7.5
            radius: 3.75
            anchors.centerIn: parent
            color: "transparent"
            border.width: 1.5
            border.color: "#FFFFFF"
            opacity: root.checked ? 0.95 : 0.60
            Behavior on opacity { NumberAnimation { duration: 200 } }
        }
    }

    // Soft floating drop shadow underneath Liquid Glass crystal droplet
    Rectangle {
        visible: Theme.liquidGlass
        x: glassThumb.x
        y: glassThumb.y + 1.5
        width: glassThumb.width
        height: glassThumb.height
        radius: height / 2
        color: root.checked
            ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Theme.isDark ? 0.36 : 0.22)
            : (Theme.isDark ? Qt.rgba(0, 0, 0, 0.38) : Qt.rgba(0.08, 0.14, 0.28, 0.14))
        Behavior on color { ColorAnimation { duration: 240 } }
    }

    // Real GPU shuding/liquid-glass Crystal Droplet Thumb (refracts track rail & dimming "ON" legibly!)
    ShaderEffect {
        id: glassThumb
        visible: Theme.liquidGlass
        property real restW: 26
        property real pressW: 31
        width: (switchMouse.pressed && root.enabled) ? pressW : restW
        height: (switchMouse.pressed && root.enabled) ? 22 : 20
        y: (parent.height - height) / 2
        x: 3 + root.slideProgress * Math.max(0, parent.width - width - 6)

        Behavior on width { NumberAnimation { duration: 130; easing.type: Easing.OutCubic } }
        Behavior on height { NumberAnimation { duration: 130; easing.type: Easing.OutCubic } }

        property variant source: trackSource
        property size itemSize: Qt.size(width, height)
        property real cornerRadius: height * 0.5
        property real refractStrength: (switchMouse.pressed && root.enabled) ? 12.0 : 8.5
        property real dispersion: 0.36
        property real rimThickness: 5.5
        property real glassAlpha: Theme.isDark ? 0.16 : 0.13
        property real isDark: Theme.isDark ? 1.0 : 0.0
        property color tintColor: Theme.isDark ? Qt.rgba(0.86, 0.92, 1.0, 1.0) : Qt.rgba(1.0, 1.0, 1.0, 1.0)
        property color accentColor: Theme.accent
        property point uvOffset: Qt.point(
            trackLayer.width > 0 ? (x / trackLayer.width) : 0.0,
            trackLayer.height > 0 ? (y / trackLayer.height) : 0.0
        )
        property point uvScale: Qt.point(
            trackLayer.width > 0 ? (width / trackLayer.width) : 1.0,
            trackLayer.height > 0 ? (height / trackLayer.height) : 1.0
        )
        property real verticalDamp: 0.32

        fragmentShader: "qrc:/shaders/liquid_lens.frag.qsb"
    }

    // Crisp Theme.accent Hollow Circle (Ring) centered inside the crystal droplet when ON (zero refraction distortion!)
    Rectangle {
        visible: Theme.liquidGlass
        width: 8.5
        height: 8.5
        radius: 4.25
        anchors.centerIn: glassThumb
        color: "transparent"
        border.width: 1.7
        border.color: Theme.accent
        scale: 0.55 + 0.45 * root.thumbRingGlow
        opacity: root.thumbRingGlow * 0.95
        Behavior on border.color { ColorAnimation { duration: 260 } }
    }

    MouseArea {
        id: switchMouse
        anchors.fill: parent
        hoverEnabled: true
        enabled: root.enabled
        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: root.toggled(!root.checked)
    }
}
