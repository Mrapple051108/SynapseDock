import QtQuick
import AgentManage

Item {
    id: root
    property int size: 30
    property bool interactive: false
    signal clicked()

    width: size
    height: size
    implicitWidth: size
    implicitHeight: size

    scale: logoMouse.pressed ? 0.93 : (logoMouse.containsMouse ? 1.06 : 1.0)
    Behavior on scale { NumberAnimation { duration: 150; easing.type: Easing.OutBack; easing.overshoot: 1.4 } }

    // Soft ambient accent halo in dark / liquid-glass mode
    Rectangle {
        anchors.centerIn: parent
        width: parent.width + 6
        height: parent.height + 6
        radius: width * 0.30
        color: Theme.accent
        opacity: (Theme.isDark || Theme.liquidGlass) ? (logoMouse.containsMouse ? 0.32 : 0.16) : (logoMouse.containsMouse ? 0.18 : 0.0)
        Behavior on opacity { NumberAnimation { duration: 180 } }
    }

    Image {
        anchors.fill: parent
        source: "qrc:/assets/app_icon_256.png"
        sourceSize: Qt.size(Math.max(64, root.size * 2), Math.max(64, root.size * 2))
        fillMode: Image.PreserveAspectFit
        smooth: true
        mipmap: true
        asynchronous: false
    }

    LiquidGlassOverlay {
        anchors.fill: parent
        cornerRadius: root.size * 0.24
        active: Theme.liquidGlass
        hovered: logoMouse.containsMouse
        pressed: logoMouse.pressed
        tinted: false
        intensity: 0.25
    }

    MouseArea {
        id: logoMouse
        anchors.fill: parent
        enabled: root.interactive
        hoverEnabled: root.interactive
        cursorShape: root.interactive ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: root.clicked()
    }
}
