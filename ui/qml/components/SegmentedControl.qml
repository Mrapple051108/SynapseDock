import QtQuick
import QtQuick.Layouts
import AgentManage

Item {
    id: root
    property var items: [] // [{ id, label, icon }]
    property string currentId: ""
    property int fontSize: 11
    property int itemHeight: 26
    property int itemPadding: 11
    signal selected(string id)

    property real indicatorX: 0
    property real indicatorW: 0
    property bool ready: false

    Component.onCompleted: Qt.callLater(function() { root.ready = true })

    implicitWidth: itemsRow.implicitWidth + 6
    implicitHeight: root.itemHeight + 6

    // Clean recessed capsule track
    Rectangle {
        id: outerTrack
        anchors.fill: parent
        radius: Theme.liquidGlass ? (height / 2) : 9
        Behavior on radius { NumberAnimation { duration: 200 } }
        color: Theme.liquidGlass
            ? (Theme.isDark ? Qt.rgba(1, 1, 1, 0.08) : Qt.rgba(0.10, 0.14, 0.24, 0.07))
            : Theme.glassSubtle
        border.width: 1
        border.color: Theme.liquidGlass
            ? (Theme.isDark ? Qt.rgba(1, 1, 1, 0.14) : Qt.rgba(1, 1, 1, 0.65))
            : Theme.hairline
        Behavior on color { ColorAnimation { duration: 160 } }
    }

    // Crisp bright white sliding pill base under the refracted labels in Liquid Glass mode
    // (eliminates smoky gray cast while letting the GPU shuding lens bend text cleanly at the curved rim!)
    Rectangle {
        id: whitePillUnderlay
        visible: Theme.liquidGlass && root.indicatorW > 0
        x: 2 + root.indicatorX
        y: 1
        width: root.indicatorW + 2
        height: root.itemHeight + 4
        radius: height / 2
        color: Theme.isDark ? Qt.rgba(0.20, 0.25, 0.36, 0.92) : Qt.rgba(1.0, 1.0, 1.0, 0.96)
        border.width: 1
        border.color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.22) : Qt.rgba(1, 1, 1, 0.95)
        Behavior on x {
            enabled: root.ready
            NumberAnimation { duration: 280; easing.type: Easing.OutBack; easing.overshoot: 0.65 }
        }
        Behavior on width {
            enabled: root.ready
            NumberAnimation { duration: 240; easing.type: Easing.OutCubic }
        }
    }

    // Labels + Standard Pill Layer (sampled by GPU shuding/liquid-glass sliding lens!)
    Item {
        id: segTrackLayer
        anchors.fill: parent

        // Standard (non-Liquid Glass) sliding solid accent indicator pill
        Rectangle {
            id: standardPill
            visible: !Theme.liquidGlass && root.indicatorW > 0
            x: 3 + root.indicatorX
            y: 3
            width: root.indicatorW
            height: root.itemHeight
            radius: 7
            color: Theme.accent

            Behavior on x {
                enabled: root.ready
                NumberAnimation { duration: 210; easing.type: Easing.OutCubic }
            }
            Behavior on width {
                enabled: root.ready
                NumberAnimation { duration: 210; easing.type: Easing.OutCubic }
            }
            Behavior on color { ColorAnimation { duration: 180 } }
        }

        Row {
            id: itemsRow
            x: 3
            y: 3
            spacing: 2

            Repeater {
                model: root.items
                delegate: Rectangle {
                    id: segDelegate
                    property bool isActive: root.currentId === modelData.id
                    implicitWidth: optRow.implicitWidth + (root.itemPadding + (Theme.liquidGlass ? 3 : 0)) * 2
                    height: root.itemHeight
                    radius: Theme.liquidGlass ? (height / 2) : 7
                    color: isActive ? Theme.navIdle : (optMouse.containsMouse ? Theme.navHover : Theme.navIdle)
                    scale: optMouse.pressed ? 0.96 : 1.0

                    Behavior on color { ColorAnimation { duration: 120 } }
                    Behavior on scale { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }

                    function syncIndicator() {
                        if (isActive && width > 0) {
                            root.indicatorX = x
                            root.indicatorW = width
                        }
                    }

                    onIsActiveChanged: syncIndicator()
                    onXChanged: syncIndicator()
                    onWidthChanged: syncIndicator()
                    Component.onCompleted: Qt.callLater(syncIndicator)

                    RowLayout {
                        id: optRow
                        anchors.centerIn: parent
                        spacing: 5

                        IconGlyph {
                            visible: Boolean(modelData.icon && modelData.icon.length > 0)
                            name: modelData.icon || ""
                            size: root.fontSize + 2
                            color: {
                                if (Theme.liquidGlass) {
                                    return segDelegate.isActive ? Theme.accent : Theme.textSecondary
                                }
                                return segDelegate.isActive ? "#FFFFFF" : Theme.textSecondary
                            }
                            Behavior on color { ColorAnimation { duration: 160 } }
                        }

                        Text {
                            text: modelData.label || ""
                            font.pixelSize: root.fontSize
                            font.weight: segDelegate.isActive ? Font.Bold : Font.Medium
                            color: {
                                if (Theme.liquidGlass) {
                                    return segDelegate.isActive ? Theme.accent : Theme.textSecondary
                                }
                                return segDelegate.isActive ? "#FFFFFF" : Theme.textSecondary
                            }
                            Behavior on color { ColorAnimation { duration: 160 } }
                        }
                    }

                    MouseArea {
                        id: optMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            if (!segDelegate.isActive) {
                                root.selected(modelData.id)
                            }
                        }
                    }
                }
            }
        }
    }

    // Live capture of segTrackLayer for the sliding optical glass lens
    ShaderEffectSource {
        id: segTrackSource
        sourceItem: segTrackLayer
        live: Theme.liquidGlass && root.visible && root.indicatorW > 0
        hideSource: false
        visible: false
    }

    Connections {
        target: Theme
        function onSceneRevisionChanged() {
            if (segTrackSource.live) segTrackSource.scheduleUpdate()
        }
    }

    // Real GPU shuding/liquid-glass crystal lens sliding over the labels
    // (pure bright crystal white base + curved-edge optical bending of Theme.accent text!)
    ShaderEffect {
        id: liquidLensPill
        visible: Theme.liquidGlass && root.indicatorW > 0
        z: 20
        x: whitePillUnderlay.x
        y: whitePillUnderlay.y
        width: whitePillUnderlay.width
        height: whitePillUnderlay.height

        property variant source: segTrackSource
        property size itemSize: Qt.size(width, height)
        property real cornerRadius: height * 0.5
        property real refractStrength: 6.5
        property real dispersion: 0.28
        property real rimThickness: 6.5
        property real glassAlpha: 0.08
        property real isDark: Theme.isDark ? 1.0 : 0.0
        property color tintColor: Theme.isDark ? Qt.rgba(0.20, 0.25, 0.36, 1.0) : Qt.rgba(1.0, 1.0, 1.0, 1.0)
        property color accentColor: Theme.accent
        property point uvOffset: Qt.point(
            segTrackLayer.width > 0 ? (x / segTrackLayer.width) : 0.0,
            segTrackLayer.height > 0 ? (y / segTrackLayer.height) : 0.0
        )
        property point uvScale: Qt.point(
            segTrackLayer.width > 0 ? (width / segTrackLayer.width) : 1.0,
            segTrackLayer.height > 0 ? (height / segTrackLayer.height) : 1.0
        )
        property real verticalDamp: 0.28

        fragmentShader: "qrc:/shaders/liquid_lens.frag.qsb"
    }
}
