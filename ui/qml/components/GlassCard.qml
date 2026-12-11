import QtQuick
import AgentManage

Rectangle {
    id: root
    property int cornerRadius: Theme.radiusCard
    property bool elevated: false
    property bool interactive: false
    property bool selected: false
    property bool hovered: false
    property bool liveRefract: false
    property color customFill: "transparent"
    property color customBorder: "transparent"

    readonly property bool useGpuRefract: root.liveRefract && Theme.liquidGlass && Theme.backdropSourceItem !== null && Theme.backdropRootItem !== null

    radius: cornerRadius
    Behavior on radius { NumberAnimation { duration: 240; easing.type: Easing.OutCubic } }

    color: {
        // When real GPU SDF refraction is active, let the shader paint the ultra-clear refracted glass body
        if (root.useGpuRefract && customFill.a <= 0.001 && !selected) return "transparent"
        if (root.useGpuRefract && customFill === Theme.sidebarBg) return "transparent"
        if (customFill.a > 0.001) return customFill
        if (selected) return Theme.accentSoft
        if (elevated) return Theme.glassElevated
        return (interactive && hovered) ? Theme.glassElevated : Theme.glassBg
    }
    border.width: Theme.liquidGlass ? (selected ? 1.4 : 0) : (selected ? 1.5 : 1)
    border.color: {
        if (customBorder.a > 0.001) return customBorder
        if (selected) return Theme.accent
        return Theme.glassBorder
    }

    Behavior on color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }
    Behavior on border.color { ColorAnimation { duration: 180; easing.type: Easing.OutCubic } }

    // Real shuding/liquid-glass GPU SDF optical refraction (bends background ribbons & beams around all curved edges!)
    Item {
        id: refractHost
        anchors.fill: parent
        z: -1
        visible: root.useGpuRefract

        property point mappedPos: Qt.point(0, 0)
        function syncMappedPos() {
            if (!visible || !Theme.backdropRootItem) return
            mappedPos = root.mapToItem(Theme.backdropRootItem, 0, 0)
        }
        onVisibleChanged: if (visible) Qt.callLater(syncMappedPos)
        Component.onCompleted: if (visible) Qt.callLater(syncMappedPos)

        Connections {
            target: root
            function onXChanged() { refractHost.syncMappedPos() }
            function onYChanged() { refractHost.syncMappedPos() }
            function onWidthChanged() { refractHost.syncMappedPos() }
            function onHeightChanged() { refractHost.syncMappedPos() }
        }
        Connections {
            target: Theme.backdropRootItem
            enabled: Theme.backdropRootItem !== null
            function onWidthChanged() { refractHost.syncMappedPos() }
            function onHeightChanged() { refractHost.syncMappedPos() }
        }
        Connections {
            target: Theme
            function onSceneRevisionChanged() {
                if (refractHost.visible) Qt.callLater(refractHost.syncMappedPos)
            }
            function onFramelessWindowChanged() {
                if (refractHost.visible) Qt.callLater(refractHost.syncMappedPos)
            }
        }

        Loader {
            anchors.fill: parent
            active: refractHost.visible && Theme.backdropSourceItem !== null && Theme.backdropRootItem !== null && Theme.backdropRootItem.width > 0 && Theme.backdropRootItem.height > 0
            sourceComponent: ShaderEffect {
                anchors.fill: parent

                property variant source: Theme.backdropSourceItem
                property size itemSize: Qt.size(width, height)
                property real cornerRadius: root.radius
                property real refractStrength: 24.0
                property real dispersion: 0.30
                property real rimThickness: 28.0
                property real glassAlpha: Theme.isDark ? 0.22 : 0.15
                property real isDark: Theme.isDark ? 1.0 : 0.0
                property color tintColor: Theme.isDark ? Qt.rgba(0.10, 0.14, 0.22, 1.0) : Qt.rgba(1.0, 1.0, 1.0, 1.0)
                property color accentColor: Theme.accent
                property point uvOffset: Qt.point(
                    Theme.backdropRootItem && Theme.backdropRootItem.width > 0 ? (refractHost.mappedPos.x / Theme.backdropRootItem.width) : 0.0,
                    Theme.backdropRootItem && Theme.backdropRootItem.height > 0 ? (refractHost.mappedPos.y / Theme.backdropRootItem.height) : 0.0
                )
                property point uvScale: Qt.point(
                    Theme.backdropRootItem && Theme.backdropRootItem.width > 0 ? (width / Theme.backdropRootItem.width) : 1.0,
                    Theme.backdropRootItem && Theme.backdropRootItem.height > 0 ? (height / Theme.backdropRootItem.height) : 1.0
                )
                property real verticalDamp: 1.0

                fragmentShader: "qrc:/shaders/liquid_lens.frag.qsb"
            }
        }
    }

    // Specular optical overlay for non-GPU-refracting cards (e.g. scrolling list rows)
    LiquidGlassOverlay {
        z: 50
        cornerRadius: root.radius
        active: Theme.liquidGlass && !root.useGpuRefract
        hovered: root.interactive && root.hovered
        tinted: root.selected
        intensity: root.elevated ? 0.95 : 0.85
    }
}
