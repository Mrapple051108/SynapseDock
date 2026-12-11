import QtQuick
import QtQuick.Layouts
import AgentManage

Item {
    id: root
    property string text: ""
    property string iconName: ""
    property string variant: "secondary" // primary | secondary | ghost | warning | danger | success
    property bool enabled: true
    property int horizontalPadding: 14
    property int verticalPadding: 6
    property int fontSize: 12
    signal clicked()

    implicitWidth: contentRow.implicitWidth + horizontalPadding * 2
    implicitHeight: Math.max(30, contentRow.implicitHeight + verticalPadding * 2)
    opacity: enabled ? 1.0 : 0.45
    scale: (mouse.pressed && enabled) ? 0.96 : ((Theme.liquidGlass && mouse.containsMouse && enabled) ? 1.015 : 1.0)
    Behavior on scale { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }

    readonly property real btnRadius: Theme.liquidGlass ? Math.min(height / 2, 15) : Theme.radiusControl

    // Soft floating elevation shadow underneath white glass buttons
    Rectangle {
        visible: root.variant !== "ghost"
        anchors.fill: btnBody
        anchors.topMargin: 2
        anchors.bottomMargin: -2
        radius: root.btnRadius
        color: Theme.isDark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(0.08, 0.14, 0.28, 0.08)
    }

    Rectangle {
        id: btnBody
        anchors.fill: parent
        radius: root.btnRadius
        Behavior on radius { NumberAnimation { duration: 200 } }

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
            if (root.variant === "warning") return hover ? Qt.darker(Theme.warning, 1.08) : Theme.warning
            if (root.variant === "danger") return hover ? Theme.danger : Theme.dangerSoft
            if (root.variant === "success") return hover ? Theme.success : Theme.successSoft
            if (root.variant === "ghost") return hover ? Theme.navHover : Theme.navIdle
            // Secondary: crisp luminous white base (light) / clean bright glass (dark)
            return Theme.isDark
                ? (hover ? Qt.rgba(1, 1, 1, 0.18) : Qt.rgba(1, 1, 1, 0.11))
                : (hover ? "#FFFFFF" : Qt.rgba(1.0, 1.0, 1.0, 0.90))
        }

        border.width: root.variant === "ghost" ? 0 : 1
        border.color: {
            if (root.variant === "primary") {
                return Theme.liquidGlass
                    ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, mouse.containsMouse ? 0.55 : 0.34)
                    : "transparent"
            }
            if (root.variant === "warning") return "transparent"
            if (root.variant === "danger") return Theme.danger
            if (root.variant === "success") return Theme.success
            return Theme.isDark
                ? Qt.rgba(1, 1, 1, mouse.containsMouse ? 0.24 : 0.15)
                : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, mouse.containsMouse ? 0.28 : 0.14)
        }

        Behavior on color { ColorAnimation { duration: 150 } }
        Behavior on border.color { ColorAnimation { duration: 150 } }

        LiquidGlassOverlay {
            z: 10
            cornerRadius: btnBody.radius
            active: Theme.liquidGlass && (root.variant !== "ghost" || mouse.containsMouse)
            hovered: mouse.containsMouse && root.enabled
            pressed: mouse.pressed && root.enabled
            tinted: root.variant === "primary"
            intensity: root.variant === "ghost" ? 0.65 : 0.72
        }

        property color iconColor: {
            if (root.variant === "primary") return Theme.liquidGlass ? Theme.accent : "#FFFFFF"
            if (root.variant === "warning") return "#FFFFFF"
            if (root.variant === "danger") return (mouse.containsMouse && root.enabled) ? "#FFFFFF" : Theme.danger
            if (root.variant === "success") return (mouse.containsMouse && root.enabled) ? "#FFFFFF" : Theme.success
            return Theme.accent
        }

        property color textColor: {
            if (root.variant === "primary") return Theme.liquidGlass ? Theme.accent : "#FFFFFF"
            if (root.variant === "warning") return "#FFFFFF"
            if (root.variant === "danger") return (mouse.containsMouse && root.enabled) ? "#FFFFFF" : Theme.danger
            if (root.variant === "success") return (mouse.containsMouse && root.enabled) ? "#FFFFFF" : Theme.success
            return Theme.textPrimary
        }

        RowLayout {
            id: contentRow
            anchors.centerIn: parent
            spacing: 6

            IconGlyph {
                visible: root.iconName.length > 0
                name: root.iconName
                size: root.fontSize + 2
                color: btnBody.iconColor
                Behavior on color { ColorAnimation { duration: 180 } }
            }

            Text {
                id: label
                visible: root.text.length > 0
                text: root.text
                font.pixelSize: root.fontSize
                font.weight: (root.variant === "primary" && Theme.liquidGlass) ? Font.DemiBold : Font.Medium
                color: btnBody.textColor
                Behavior on color { ColorAnimation { duration: 180 } }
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
}
