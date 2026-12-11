import QtQuick
import QtQuick.Controls
import AgentManage

Item {
    id: root
    property string iconName: "edit"
    property string tooltip: ""
    property string variant: "ghost" // ghost | secondary | primary | danger | success
    property bool enabled: true
    property bool spinning: false
    property bool circular: false
    property int buttonSize: 30
    property int iconSize: 15
    signal clicked()

    implicitWidth: buttonSize
    implicitHeight: buttonSize
    opacity: enabled ? 1.0 : 0.42
    scale: (mouse.pressed && enabled) ? 0.90 : ((Theme.liquidGlass && mouse.containsMouse && enabled) ? 1.05 : 1.0)
    Behavior on scale { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }

    readonly property real btnRadius: (circular || Theme.liquidGlass) ? (buttonSize / 2) : 8

    // Soft subtle lift shadow for white/glass icon buttons
    Rectangle {
        visible: root.variant === "secondary" || root.variant === "primary" || (Theme.liquidGlass && mouse.containsMouse)
        anchors.fill: btnRect
        anchors.topMargin: 1.5
        anchors.bottomMargin: -1.5
        radius: root.btnRadius
        color: Theme.isDark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(0.08, 0.14, 0.28, 0.08)
    }

    Rectangle {
        id: btnRect
        anchors.fill: parent
        radius: root.btnRadius
        Behavior on radius { NumberAnimation { duration: 180 } }

        color: {
            var hover = mouse.containsMouse && root.enabled
            if (root.variant === "primary") {
                if (Theme.liquidGlass) {
                    return Theme.isDark
                        ? (hover ? Qt.rgba(1, 1, 1, 0.22) : Qt.rgba(1, 1, 1, 0.15))
                        : (hover ? "#FFFFFF" : Qt.rgba(1.0, 1.0, 1.0, 0.94))
                }
                return hover ? Theme.accentHover : Theme.accent
            }
            if (root.variant === "danger") return hover ? Theme.danger : Theme.dangerSoft
            if (root.variant === "success") return hover ? Theme.success : Theme.successSoft
            if (root.variant === "secondary") {
                return Theme.isDark
                    ? (hover ? Qt.rgba(1, 1, 1, 0.20) : Qt.rgba(1, 1, 1, 0.12))
                    : (hover ? "#FFFFFF" : Qt.rgba(1.0, 1.0, 1.0, 0.92))
            }
            return hover
                ? (Theme.isDark ? Qt.rgba(1, 1, 1, 0.15) : Qt.rgba(1, 1, 1, 0.85))
                : Theme.navIdle
        }

        border.width: (root.variant === "secondary" || (root.variant === "primary" && Theme.liquidGlass)) ? 1 : 0
        border.color: Theme.isDark
            ? Qt.rgba(1, 1, 1, mouse.containsMouse ? 0.24 : 0.14)
            : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, mouse.containsMouse ? 0.28 : 0.14)
        Behavior on color { ColorAnimation { duration: 130 } }
        Behavior on border.color { ColorAnimation { duration: 130 } }

        LiquidGlassOverlay {
            z: 10
            cornerRadius: btnRect.radius
            active: Theme.liquidGlass && (root.variant === "secondary" || root.variant === "primary" || mouse.containsMouse)
            hovered: mouse.containsMouse && root.enabled
            pressed: mouse.pressed && root.enabled
            tinted: root.variant === "primary"
            intensity: 0.72
        }

        IconGlyph {
            id: glyph
            anchors.centerIn: parent
            name: root.iconName
            size: root.iconSize
            color: {
                if (root.variant === "primary") return Theme.liquidGlass ? Theme.accent : "#FFFFFF"
                if (root.variant === "danger") return (mouse.containsMouse && root.enabled) ? "#FFFFFF" : Theme.danger
                if (root.variant === "success") return (mouse.containsMouse && root.enabled) ? "#FFFFFF" : Theme.success
                if (root.variant === "secondary") return Theme.accent
                return mouse.containsMouse ? Theme.accent : Theme.textSecondary
            }
            Behavior on color { ColorAnimation { duration: 160 } }

            RotationAnimation on rotation {
                running: root.spinning
                loops: Animation.Infinite
                from: 0
                to: 360
                duration: 900
                onRunningChanged: {
                    if (!running) glyph.rotation = 0
                }
            }
        }
    }

    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        enabled: root.enabled
        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: root.clicked()
    }

    ToolTip {
        id: tip
        visible: root.tooltip.length > 0 && mouse.containsMouse && !mouse.pressed
        text: root.tooltip
        delay: 420
        timeout: 2200
        y: root.height + 6

        background: Rectangle {
            radius: Theme.liquidGlass ? 10 : 7
            color: Theme.liquidGlass
                ? (Theme.isDark ? Qt.rgba(0.11, 0.15, 0.24, 0.86) : Qt.rgba(1.0, 1.0, 1.0, 0.90))
                : Theme.tooltipBg
            border.width: Theme.liquidGlass ? 0 : 1
            border.color: Qt.rgba(1, 1, 1, 0.12)

            LiquidGlassOverlay {
                cornerRadius: parent.radius
                active: Theme.liquidGlass
                intensity: 0.95
            }
        }
        contentItem: Text {
            text: tip.text
            font.pixelSize: 11
            font.weight: Theme.liquidGlass ? Font.Medium : Font.Normal
            color: Theme.liquidGlass ? Theme.textPrimary : "#F8FAFC"
        }
    }
}
