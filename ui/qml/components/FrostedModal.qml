import QtQuick
import QtQuick.Effects
import AgentManage

Item {
    id: root
    anchors.fill: parent
    visible: animProgress > 0.01

    property bool open: false
    property Item blurSourceItem: null
    property bool dismissOnBackdropClick: true
    property real modalWidth: 680
    property real modalHeight: 500
    property int cornerRadius: 18
    default property alias content: bodyHost.data
    signal dismissRequested()

    property real animProgress: open ? 1.0 : 0.0
    Behavior on animProgress { NumberAnimation { duration: 210; easing.type: Easing.OutCubic } }

    // Full-window 1:1 pixel-aligned frosted blur over full opaque scene (zero offset / zero ghosting)
    MultiEffect {
        anchors.fill: parent
        source: root.blurSourceItem
        visible: root.visible && root.blurSourceItem !== null
        autoPaddingEnabled: false
        blurEnabled: true
        blur: 0.72
        blurMax: 32
        opacity: root.animProgress
    }

    // Translucent frosted scrim
    Rectangle {
        anchors.fill: parent
        color: Theme.modalBackdropScrim
        opacity: root.animProgress

        MouseArea {
            anchors.fill: parent
            onClicked: {
                if (root.dismissOnBackdropClick) root.dismissRequested()
            }
        }
    }

    // Centered modal assembly (soft shadow + frosted outer rim plate + solid window body)
    Item {
        anchors.fill: parent
        opacity: root.animProgress
        scale: 0.95 + 0.05 * root.animProgress

        // Soft drop-shadow aura
        Rectangle {
            anchors.fill: rimPlate
            anchors.margins: -8
            radius: root.cornerRadius + 11
            color: Theme.isDark ? Qt.rgba(0, 0, 0, 0.34) : Qt.rgba(0.06, 0.10, 0.22, 0.11)
        }

        // Frosted / Liquid Glass outer rim plate
        Rectangle {
            id: rimPlate
            anchors.fill: innerWindow
            anchors.margins: -7
            radius: root.cornerRadius + 6
            color: Theme.modalRimFill
            border.width: Theme.liquidGlass ? 0 : 1
            border.color: Theme.modalRimBorder
            Behavior on color { ColorAnimation { duration: 220 } }

            LiquidGlassOverlay {
                cornerRadius: rimPlate.radius
                active: Theme.liquidGlass
                intensity: 1.0
            }
        }

        // Solid / Liquid Glass modal content body (blocks clicks & prevents background text bleed-through)
        Rectangle {
            id: innerWindow
            anchors.centerIn: parent
            width: Math.min(root.modalWidth, root.width - 48)
            height: Math.min(root.modalHeight, root.height - 56)
            radius: root.cornerRadius
            color: Theme.modalSurface
            border.width: Theme.liquidGlass ? 0 : 1
            border.color: Theme.modalInnerBorder
            clip: true
            Behavior on color { ColorAnimation { duration: 220 } }

            MouseArea {
                anchors.fill: parent
                onClicked: {}
            }

            Item {
                id: bodyHost
                anchors.fill: parent
            }

            LiquidGlassOverlay {
                z: 99
                cornerRadius: innerWindow.radius
                active: Theme.liquidGlass
                intensity: 0.72
            }
        }
    }
}
