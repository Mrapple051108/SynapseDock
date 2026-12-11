import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import QtQuick.Effects
import AgentManage

ApplicationWindow {
    id: win
    width: 1260
    height: 820
    minimumWidth: 980
    minimumHeight: 640
    visible: false
    title: "SynapseDock · 多智能体与记忆中枢"
    color: "transparent"
    background: Item {}

    onClosing: function(close) {
        if (typeof Tray !== "undefined" && Tray && Tray.trayAvailable()) {
            close.accepted = false
            win.hide()
            Tray.notifyMinimizedOnce()
        }
    }

    readonly property bool isWindowedFrameless: Theme.framelessWindow && win.visibility !== Window.Maximized && win.visibility !== Window.FullScreen
    readonly property bool hasGlassBezel: isWindowedFrameless && Theme.liquidGlass
    readonly property int shellMargin: isWindowedFrameless ? 12 : 0
    readonly property int bezelThickness: hasGlassBezel ? 7 : 0
    readonly property int outerRadius: (isWindowedFrameless && Theme.roundedWindow) ? (hasGlassBezel ? 24 : 18) : 0
    readonly property int shellRadius: Math.max(0, outerRadius - bezelThickness)

    function toggleMaximize() {
        if (win.visibility === Window.Maximized || win.visibility === Window.FullScreen) {
            win.showNormal()
        } else {
            win.showMaximized()
        }
    }

    function syncAppearanceFromCore() {
        Theme.isDark = (Core.currentTheme === "dark")
        Theme.accentPreset = Core.accentPreset
        Theme.backgroundTheme = Core.backgroundTheme
        Theme.framelessWindow = Core.framelessWindow
        Theme.roundedWindow = Core.roundedWindow
        Theme.liquidGlass = Core.liquidGlass
        Core.applyWindowStyle(win, Theme.framelessWindow, Theme.isDark, Theme.roundedWindow)
    }

    property string currentSection: "skills" // skills | prompt | quota | rag
    property bool sidebarCollapsed: false
    property var platforms: []
    property string activePlatformId: Core.activePlatform
    property var quotaData: null
    property bool quotaRefreshing: false

    function currentPlatformObj() {
        for (var i = 0; i < platforms.length; i++) {
            if (platforms[i].id === activePlatformId) return platforms[i]
        }
        return platforms.length > 0 ? platforms[0] : ({ "id": "antigravity", "short_name": "Antigravity", "write_supported": true })
    }

    function quotaSummaryFor(pid) {
        if (!quotaData || !quotaData.summaries) return null
        for (var i = 0; i < quotaData.summaries.length; i++) {
            if (quotaData.summaries[i].platform === pid) return quotaData.summaries[i]
        }
        return null
    }

    function refreshPlatforms() {
        var res = Core.callCore("discover_platforms", {})
        if (res.ok && res.data) {
            platforms = res.data
        }
    }

    function loadQuotaFast() {
        var res = Core.callCore("get_quota_analytics", { "live_refresh": false })
        if (res.ok && res.data) {
            quotaData = res.data
        }
    }

    function refreshQuotaLive(silent) {
        if (quotaRefreshing) return
        quotaRefreshing = true
        Core.callCoreAsync("quota_live", "get_quota_analytics", { "live_refresh": true })
        if (!silent) {
            showToast("info", "正在后台探测 Codex 与 Antigravity 实时额度...")
        }
    }

    function showToast(kind, text) {
        toastKind = kind
        toastMessage = text
        toastVisible = true
        toastTimer.restart()
    }

    property int platformDir: 1
    property int sectionDir: 1

    function platformIndex(pid) {
        for (var i = 0; i < platforms.length; i++) {
            if (platforms[i].id === pid) return i
        }
        return 0
    }

    function sectionIndex(sec) {
        if (sec === "skills") return 0
        if (sec === "prompt") return 1
        if (sec === "quota") return 2
        return 3
    }

    function switchSection(nextSection) {
        if (currentSection === nextSection) return
        sectionDir = sectionIndex(nextSection) >= sectionIndex(currentSection) ? 1 : -1
        platformSwitchAnim.stop()
        platformChipAnim.stop()
        currentSection = nextSection
        pageEnterAnim.restart()
        sectionTitleAnim.restart()
        platformChipSectionAnim.restart()
        if (nextSection === "quota") {
            Qt.callLater(quotaView.replayAllCharts)
        } else if (nextSection === "rag") {
            Qt.callLater(ragView.refreshOverview)
        }
    }

    function switchPlatform(nextId) {
        if (!nextId || activePlatformId === nextId) return
        platformDir = platformIndex(nextId) >= platformIndex(activePlatformId) ? 1 : -1
        pageEnterAnim.stop()
        platformChipSectionAnim.stop()
        activePlatformId = nextId
        Core.activePlatform = nextId
        platformSwitchAnim.restart()
        platformChipAnim.restart()
    }

    property string toastKind: "info"
    property string toastMessage: ""
    property bool toastVisible: false

    Timer {
        id: toastTimer
        interval: 2250
        onTriggered: win.toastVisible = false
    }

    ParallelAnimation {
        id: pageEnterAnim
        NumberAnimation {
            target: viewContainer
            property: "opacity"
            from: 0.25
            to: 1.0
            duration: 220
            easing.type: Easing.OutCubic
        }
        PropertyAction {
            target: viewTranslate
            property: "x"
            value: 0
        }
        NumberAnimation {
            target: viewTranslate
            property: "y"
            from: win.sectionDir * 12
            to: 0
            duration: 220
            easing.type: Easing.OutCubic
        }
    }

    ParallelAnimation {
        id: platformSwitchAnim
        NumberAnimation {
            target: viewContainer
            property: "opacity"
            from: 0.20
            to: 1.0
            duration: 240
            easing.type: Easing.OutCubic
        }
        PropertyAction {
            target: viewTranslate
            property: "y"
            value: 0
        }
        NumberAnimation {
            target: viewTranslate
            property: "x"
            from: win.platformDir * 18
            to: 0
            duration: 240
            easing.type: Easing.OutCubic
        }
    }

    ParallelAnimation {
        id: sectionTitleAnim
        NumberAnimation {
            target: sectionTitleWrap
            property: "opacity"
            from: 0.2
            to: 1.0
            duration: 210
            easing.type: Easing.OutCubic
        }
        NumberAnimation {
            target: titleTranslate
            property: "y"
            from: win.sectionDir * 8
            to: 0
            duration: 210
            easing.type: Easing.OutCubic
        }
        NumberAnimation {
            target: sectionIconBox
            property: "scale"
            from: 0.80
            to: 1.0
            duration: 230
            easing.type: Easing.OutBack
            easing.overshoot: 1.35
        }
    }

    ParallelAnimation {
        id: platformChipAnim
        NumberAnimation {
            target: platformChip
            property: "scale"
            from: 0.86
            to: 1.0
            duration: 220
            easing.type: Easing.OutBack
            easing.overshoot: 1.35
        }
        NumberAnimation {
            target: platformChip
            property: "opacity"
            from: 0.25
            to: 1.0
            duration: 180
            easing.type: Easing.OutCubic
        }
        PropertyAction {
            target: chipTranslate
            property: "y"
            value: 0
        }
        NumberAnimation {
            target: chipTranslate
            property: "x"
            from: win.platformDir * 10
            to: 0
            duration: 220
            easing.type: Easing.OutCubic
        }
    }

    ParallelAnimation {
        id: platformChipSectionAnim
        NumberAnimation {
            target: platformChip
            property: "scale"
            from: 0.90
            to: 1.0
            duration: 220
            easing.type: Easing.OutBack
            easing.overshoot: 1.3
        }
        NumberAnimation {
            target: platformChip
            property: "opacity"
            from: 0.45
            to: 1.0
            duration: 190
            easing.type: Easing.OutCubic
        }
        PropertyAction {
            target: chipTranslate
            property: "x"
            value: 0
        }
        NumberAnimation {
            target: chipTranslate
            property: "y"
            from: win.sectionDir * 6
            to: 0
            duration: 210
            easing.type: Easing.OutCubic
        }
    }

    Component.onCompleted: {
        syncAppearanceFromCore()
        Theme.backdropSourceItem = ambientGlassSource
        Theme.backdropRootItem = fullSceneLayer
        win.visible = true
        refreshPlatforms()
        loadQuotaFast()
        refreshQuotaLive(true)
        Core.callCoreAsync("rag_boot_daemon", "rag_ensure_daemon", {})
    }

    Connections {
        target: Core
        function onCurrentThemeChanged() {
            win.syncAppearanceFromCore()
        }
        function onUiPrefsChanged() {
            win.syncAppearanceFromCore()
        }
        function onWindowRecreated() {
            if (Theme.liquidGlass && ambientGlassSource.live) {
                ambientGlassSource.scheduleUpdate()
            }
            Qt.callLater(function() {
                if (Theme.liquidGlass && ambientGlassSource.live) {
                    ambientGlassSource.scheduleUpdate()
                }
                Theme.sceneRevision = Theme.sceneRevision + 1
            })
        }
        function onAsyncResultReady(requestId, result) {
            if (requestId === "quota_live") {
                win.quotaRefreshing = false
                if (result.ok && result.data) {
                    win.quotaData = result.data
                } else if (result.error) {
                    win.showToast("warning", result.error.message || "实时额度刷新失败")
                }
            } else if (requestId === "rag_boot_daemon" && result.ok) {
                ragView.refreshOverview()
            }
        }
    }

    // Soft floating outer shadow for frameless windowed mode
    Rectangle {
        anchors.fill: windowGlassBezel
        anchors.margins: -7
        radius: win.outerRadius + 6
        color: Theme.isDark ? Qt.rgba(0, 0, 0, 0.36) : Qt.rgba(0.06, 0.10, 0.22, 0.11)
        visible: win.isWindowedFrameless
    }
    Rectangle {
        anchors.fill: windowGlassBezel
        anchors.margins: -3
        radius: win.outerRadius + 3
        color: Theme.isDark ? Qt.rgba(0, 0, 0, 0.24) : Qt.rgba(0.06, 0.10, 0.22, 0.08)
        visible: win.isWindowedFrameless
    }

    // Translucent Liquid Glass Outer Window Frame / Bezel (real desktop transparency around the entire edge!)
    Rectangle {
        id: windowGlassBezel
        anchors.fill: parent
        anchors.margins: win.shellMargin
        radius: win.outerRadius
        color: win.hasGlassBezel
            ? (Theme.isDark ? Qt.rgba(0.14, 0.19, 0.30, 0.36) : Qt.rgba(1.0, 1.0, 1.0, 0.30))
            : "transparent"
        border.width: (win.isWindowedFrameless && !win.hasGlassBezel) ? 1 : 0
        border.color: Theme.isDark ? Qt.rgba(1, 1, 1, 0.18) : Qt.rgba(0.15, 0.22, 0.38, 0.18)
        Behavior on color { ColorAnimation { duration: 280; easing.type: Easing.OutCubic } }

        // Chromatic Fresnel Specular Rim wrapping the entire translucent Liquid Glass window bezel!
        LiquidGlassOverlay {
            z: 2
            cornerRadius: win.outerRadius
            active: win.hasGlassBezel
            intensity: 1.0
        }
    }

    // Pixel-exact rounded corner mask for inner clipped workspace
    Rectangle {
        id: windowRoundMask
        anchors.fill: windowClipContainer
        radius: win.shellRadius
        visible: false
        layer.enabled: win.shellRadius > 0
    }

    // Root clipped application frame (concentric inside translucent Liquid Glass outer bezel!)
    Item {
        id: windowClipContainer
        anchors.fill: windowGlassBezel
        anchors.margins: win.bezelThickness
        layer.enabled: win.shellRadius > 0
        layer.effect: MultiEffect {
            autoPaddingEnabled: false
            maskEnabled: true
            maskSource: windowRoundMask
        }

    // Unified scene (AmbientBackground + Workspace) so modal blur is 1:1 aligned with zero ghosting
    Item {
        id: fullSceneLayer
        anchors.fill: parent
        z: 1

    // Selectable Multi-Theme Ambient Background Layer (5 live scenes; subtly crystal-translucent in frameless Liquid Glass!)
    AmbientBackground {
        id: ambientBgLayer
        anchors.fill: parent
        z: 0
        opacity: win.hasGlassBezel ? 0.94 : 1.0
        Behavior on opacity { NumberAnimation { duration: 280 } }
        themeId: Theme.backgroundTheme
        activePlatformId: win.activePlatformId
        activeSection: win.currentSection
        liquidBoost: Theme.liquidGlass
    }

    // Shared crisp micro-softened vibrancy backdrop sampled by Liquid Glass GPU refraction shader
    // Wrapped in a dedicated ShaderEffectSource (always a valid QSGTextureProvider across toggles & RHI recreations!)
    MultiEffect {
        id: ambientGlassBackdrop
        anchors.fill: parent
        z: 0
        source: ambientBgLayer
        autoPaddingEnabled: false
        blurEnabled: true
        blur: 0.12
        blurMax: 8
        saturation: 0.26
        brightness: Theme.isDark ? 0.04 : 0.02
        visible: Theme.liquidGlass
    }

    ShaderEffectSource {
        id: ambientGlassSource
        sourceItem: ambientGlassBackdrop
        live: Theme.liquidGlass
        hideSource: true
        visible: false
    }

    // Main workspace container
    Item {
        id: mainWorkspaceLayer
        anchors.fill: parent
        z: 1

        RowLayout {
            anchors.fill: parent
            anchors.margins: 12
            spacing: 12

        // Collapsible Left Sidebar
        GlassCard {
            Layout.preferredWidth: win.sidebarCollapsed ? 76 : 248
            Layout.fillHeight: true
            cornerRadius: Theme.liquidGlass ? 20 : 16
            customFill: Theme.sidebarBg
            liveRefract: true
            clip: true

            Behavior on Layout.preferredWidth { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 12
                spacing: 12

                // Brand & Collapse Toggle (also acts as frameless drag handle!)
                Item {
                    Layout.fillWidth: true
                    implicitHeight: 38

                    MouseArea {
                        anchors.fill: parent
                        enabled: Theme.framelessWindow
                        onPressed: win.startSystemMove()
                        onDoubleClicked: win.toggleMaximize()
                    }

                    RowLayout {
                        anchors.fill: parent
                        spacing: win.sidebarCollapsed ? 0 : 9

                        AppLogo {
                            Layout.alignment: win.sidebarCollapsed ? (Qt.AlignHCenter | Qt.AlignVCenter) : Qt.AlignVCenter
                            size: win.sidebarCollapsed ? 34 : 32
                            interactive: win.sidebarCollapsed
                            onClicked: {
                                if (win.sidebarCollapsed) {
                                    win.sidebarCollapsed = false
                                }
                            }
                        }

                        ColumnLayout {
                            visible: !win.sidebarCollapsed
                            Layout.fillWidth: true
                            spacing: 0
                            Text {
                                text: "SynapseDock"
                                font.pixelSize: 15
                                font.bold: true
                                color: Theme.textPrimary
                            }
                            Text {
                                text: "v" + Core.coreVersion
                                font.pixelSize: 10
                                color: Theme.textMuted
                            }
                        }

                        IconButton {
                            visible: !win.sidebarCollapsed
                            Layout.alignment: Qt.AlignVCenter
                            iconName: "sidebar"
                            tooltip: "收起侧边栏"
                            variant: "ghost"
                            onClicked: win.sidebarCollapsed = true
                        }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.hairline }

                // Discovered Platforms with Real Icons + Inline Quota
                Text {
                    visible: !win.sidebarCollapsed
                    text: "已发现平台"
                    font.pixelSize: 11
                    font.weight: Font.DemiBold
                    color: Theme.textSecondary
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 7
                    Repeater {
                        model: win.platforms
                        delegate: PlatformBadge {
                            Layout.fillWidth: true
                            platformId: modelData.id
                            title: modelData.short_name
                            installed: modelData.installed
                            writeSupported: modelData.write_supported
                            skillCount: modelData.skill_count
                            compact: win.sidebarCollapsed
                            quotaSummary: win.quotaSummaryFor(modelData.id)
                            selected: win.activePlatformId === modelData.id
                            onClicked: win.switchPlatform(modelData.id)
                        }
                    }
                }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.hairline }

                // Navigation Items (Iconified & Flat)
                Text {
                    visible: !win.sidebarCollapsed
                    text: "工作区"
                    font.pixelSize: 11
                    font.weight: Font.DemiBold
                    color: Theme.textSecondary
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 5
                    Repeater {
                        model: [
                            { id: "skills", icon: "skills", title: "Skill 技能" },
                            { id: "prompt", icon: "persona", title: "提示词与人设" },
                            { id: "quota", icon: "quota", title: "额度与统计" },
                            { id: "rag", icon: "rag", title: "RAG 知识库" }
                        ]
                        delegate: Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 40
                            radius: 10
                            property bool isAct: win.currentSection === modelData.id
                            color: isAct ? Theme.navActive : (navMouse.containsMouse ? Theme.navHover : Theme.navIdle)
                            border.width: isAct ? 1 : 0
                            border.color: Theme.accent
                            scale: navMouse.pressed ? 0.97 : 1.0
                            Behavior on color { ColorAnimation { duration: 130 } }
                            Behavior on border.color { ColorAnimation { duration: 150 } }
                            Behavior on scale { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: win.sidebarCollapsed ? 0 : 12
                                anchors.rightMargin: win.sidebarCollapsed ? 0 : 10
                                spacing: 10

                                // Active indicator bar (fixed slot so RowLayout centers cleanly; inner bar expands symmetrically from exact center)
                                Item {
                                    visible: !win.sidebarCollapsed
                                    Layout.preferredWidth: 3
                                    Layout.preferredHeight: 18
                                    Layout.alignment: Qt.AlignVCenter

                                    Rectangle {
                                        anchors.centerIn: parent
                                        width: 3
                                        height: isAct ? 18 : 0
                                        opacity: isAct ? 1.0 : 0.0
                                        radius: 1.5
                                        color: Theme.accent
                                        Behavior on height { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
                                        Behavior on opacity { NumberAnimation { duration: 160 } }
                                    }
                                }

                                IconGlyph {
                                    Layout.alignment: win.sidebarCollapsed ? Qt.AlignCenter : Qt.AlignVCenter
                                    name: modelData.icon
                                    size: 16
                                    filled: isAct
                                    color: isAct ? Theme.accent : Theme.textSecondary
                                    Behavior on color { ColorAnimation { duration: 150 } }
                                }

                                Text {
                                    visible: !win.sidebarCollapsed
                                    text: modelData.title
                                    font.pixelSize: 13
                                    font.weight: isAct ? Font.DemiBold : Font.Medium
                                    color: isAct ? Theme.accent : Theme.textPrimary
                                    Layout.fillWidth: true
                                }
                            }

                            MouseArea {
                                id: navMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: win.switchSection(modelData.id)
                            }
                        }
                    }
                }

                Item { Layout.fillHeight: true }

                Rectangle { Layout.fillWidth: true; height: 1; color: Theme.hairline }

                // Compact Footer Actions (Bottom-Left Personalization Entry + Data Folder)
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 7

                    // Expanded: Sleek Personalization Pill Button
                    Rectangle {
                        id: personalizePill
                        visible: !win.sidebarCollapsed
                        Layout.fillWidth: true
                        implicitHeight: 36
                        radius: Theme.liquidGlass ? 12 : 10
                        color: persMouse.containsMouse ? Theme.accentSoft : Theme.glassSubtle
                        border.width: Theme.liquidGlass ? 0 : 1
                        border.color: persMouse.containsMouse ? Theme.accent : Theme.hairline
                        scale: persMouse.pressed ? 0.96 : 1.0
                        Behavior on color { ColorAnimation { duration: 150 } }
                        Behavior on border.color { ColorAnimation { duration: 150 } }
                        Behavior on scale { NumberAnimation { duration: 95; easing.type: Easing.OutCubic } }

                        LiquidGlassOverlay {
                            cornerRadius: personalizePill.radius
                            active: Theme.liquidGlass
                            hovered: persMouse.containsMouse
                            pressed: persMouse.pressed
                            intensity: 0.95
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 11
                            anchors.rightMargin: 11
                            spacing: 8

                            IconGlyph {
                                name: "palette"
                                size: 15
                                color: Theme.accent
                                Behavior on color { ColorAnimation { duration: 240 } }
                            }

                            Text {
                                text: "个性化"
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                                color: Theme.textPrimary
                                Layout.fillWidth: true
                            }

                            // Live accent color swatch indicator
                            Rectangle {
                                width: 9
                                height: 9
                                radius: 4.5
                                color: Theme.accent
                                border.width: 1
                                border.color: Qt.rgba(1, 1, 1, 0.55)
                                Behavior on color { ColorAnimation { duration: 260 } }
                            }
                        }

                        MouseArea {
                            id: persMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: personalizationModal.open = true
                        }
                    }

                    // Collapsed: Compact Personalization Icon Button
                    IconButton {
                        visible: win.sidebarCollapsed
                        Layout.alignment: Qt.AlignHCenter
                        iconName: "palette"
                        tooltip: "个性化与高级视效"
                        variant: "secondary"
                        circular: Theme.liquidGlass
                        onClicked: personalizationModal.open = true
                    }

                    IconButton {
                        visible: !win.sidebarCollapsed
                        iconName: "folder"
                        tooltip: "打开数据与收容目录"
                        variant: "secondary"
                        buttonSize: 36
                        circular: Theme.liquidGlass
                        onClicked: Core.openInExplorer(Core.dataDir)
                    }
                }
            }
        }

        // Right Main Workspace
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 10

            // Slim Top Context Bar (also acts as draggable titlebar & hosts built-in window controls in frameless mode)
            GlassCard {
                Layout.fillWidth: true
                implicitHeight: 48
                cornerRadius: Theme.liquidGlass ? 16 : 13
                liveRefract: true

                // Native frameless window drag & double-click maximize
                MouseArea {
                    anchors.fill: parent
                    enabled: Theme.framelessWindow
                    onPressed: win.startSystemMove()
                    onDoubleClicked: win.toggleMaximize()
                }

                RowLayout {
                    id: topBarRow
                    anchors.fill: parent
                    anchors.leftMargin: 14
                    anchors.rightMargin: Theme.framelessWindow ? 10 : 14
                    spacing: 10

                    property var pObj: win.currentPlatformObj()

                    // Left: Animated section icon badge + title
                    RowLayout {
                        id: sectionTitleWrap
                        spacing: 9
                        transform: Translate { id: titleTranslate; y: 0 }

                        Rectangle {
                            id: sectionIconBox
                            width: 28
                            height: 28
                            radius: 8
                            color: Theme.accentSoft

                            IconGlyph {
                                anchors.centerIn: parent
                                size: 15
                                color: Theme.accent
                                name: {
                                    if (win.currentSection === "skills") return "skills"
                                    if (win.currentSection === "prompt") return "persona"
                                    if (win.currentSection === "quota") return "quota"
                                    return "rag"
                                }
                            }
                        }

                        Text {
                            text: {
                                if (win.currentSection === "skills") return "Skill 技能管理"
                                if (win.currentSection === "prompt") return "系统提示词与人设"
                                if (win.currentSection === "quota") return "额度与上下文统计"
                                return "RAG 知识库与记忆中心"
                            }
                            font.pixelSize: 15
                            font.bold: true
                            color: Theme.textPrimary
                        }
                    }

                    Item { Layout.fillWidth: true }

                    // Right cluster: Platform chip (properly sized + animated on both platform & workspace switches) + hairline + refresh
                    Rectangle {
                        id: platformChip
                        radius: 15
                        color: Theme.accentSoft
                        border.width: Theme.liquidGlass ? 0 : 1
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                        implicitWidth: pChipRow.implicitWidth + 18
                        implicitHeight: 30
                        transform: Translate { id: chipTranslate; x: 0; y: 0 }
                        Behavior on color { ColorAnimation { duration: 220 } }

                        LiquidGlassOverlay {
                            cornerRadius: 15
                            active: Theme.liquidGlass
                            tinted: true
                            intensity: 0.92
                        }

                        RowLayout {
                            id: pChipRow
                            anchors.centerIn: parent
                            spacing: 6

                            Image {
                                Layout.preferredWidth: 18
                                Layout.preferredHeight: 18
                                Layout.maximumWidth: 18
                                Layout.maximumHeight: 18
                                sourceSize: Qt.size(36, 36)
                                source: "image://platformicon/" + win.activePlatformId + "?" + Core.iconRevision
                                fillMode: Image.PreserveAspectFit
                                smooth: true
                                mipmap: true
                            }

                            Text {
                                text: topBarRow.pObj.short_name || win.activePlatformId
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                                color: Theme.accent
                            }

                            Rectangle {
                                radius: 999
                                color: topBarRow.pObj.write_supported ? Theme.successSoft : Theme.glassBg
                                implicitWidth: modeBadgeTxt.implicitWidth + 10
                                implicitHeight: 18
                                Text {
                                    id: modeBadgeTxt
                                    anchors.centerIn: parent
                                    text: topBarRow.pObj.write_supported ? "读写" : "只读"
                                    font.pixelSize: 10
                                    font.weight: Font.Medium
                                    color: topBarRow.pObj.write_supported ? Theme.success : Theme.textSecondary
                                }
                            }
                        }
                    }

                    Rectangle {
                        Layout.preferredWidth: 1
                        Layout.preferredHeight: 18
                        Layout.alignment: Qt.AlignVCenter
                        color: Theme.hairline
                    }

                    IconButton {
                        iconName: "refresh"
                        tooltip: "重新扫描平台并刷新额度"
                        variant: "ghost"
                        circular: Theme.liquidGlass
                        spinning: win.quotaRefreshing
                        onClicked: {
                            win.refreshPlatforms()
                            skillsView.refreshSkills()
                            promptView.refreshAll()
                            win.refreshQuotaLive(true)
                            win.showToast("info", "已重新扫描本地智能体平台与额度状态")
                        }
                    }

                    // Frameless Built-in Window Controls (smoothly revealed when frameless mode is enabled)
                    Item {
                        id: framelessControlsWrap
                        visible: opacity > 0.01
                        opacity: Theme.framelessWindow ? 1.0 : 0.0
                        Layout.preferredWidth: Theme.framelessWindow ? (winCtrlInner.implicitWidth + 4) : 0
                        Layout.preferredHeight: 32
                        clip: true

                        Behavior on opacity { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
                        Behavior on Layout.preferredWidth { NumberAnimation { duration: 240; easing.type: Easing.OutCubic } }

                        RowLayout {
                            id: winCtrlInner
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.right: parent.right
                            spacing: 8

                            Rectangle {
                                Layout.preferredWidth: 1
                                Layout.preferredHeight: 18
                                Layout.alignment: Qt.AlignVCenter
                                color: Theme.hairline
                            }

                            // Sleek Liquid Glass / Minimal Window Control Capsule
                            Rectangle {
                                id: winCtrlCapsule
                                radius: Theme.liquidGlass ? 15 : 10
                                implicitWidth: winBtnsRow.implicitWidth + 8
                                implicitHeight: 30
                                color: Theme.liquidGlass ? Theme.glassSubtle : "transparent"
                                border.width: 0

                                LiquidGlassOverlay {
                                    cornerRadius: winCtrlCapsule.radius
                                    active: Theme.liquidGlass
                                    intensity: 0.92
                                }

                                RowLayout {
                                    id: winBtnsRow
                                    anchors.centerIn: parent
                                    spacing: 4

                                    // Minimize
                                    IconButton {
                                        iconName: "winMin"
                                        tooltip: "最小化"
                                        variant: "ghost"
                                        circular: true
                                        buttonSize: 26
                                        iconSize: 13
                                        onClicked: win.showMinimized()
                                    }

                                    // Maximize / Restore
                                    IconButton {
                                        iconName: (win.visibility === Window.Maximized || win.visibility === Window.FullScreen) ? "winRestore" : "winMax"
                                        tooltip: (win.visibility === Window.Maximized || win.visibility === Window.FullScreen) ? "还原窗口" : "最大化"
                                        variant: "ghost"
                                        circular: true
                                        buttonSize: 26
                                        iconSize: 13
                                        onClicked: win.toggleMaximize()
                                    }

                                    // Close (crimson hover)
                                    Rectangle {
                                        width: 26; height: 26; radius: 13
                                        color: closeBtnMouse.containsMouse ? "#EF4444" : Theme.navIdle
                                        scale: closeBtnMouse.pressed ? 0.90 : 1.0
                                        Behavior on color { ColorAnimation { duration: 130 } }
                                        Behavior on scale { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }

                                        IconGlyph {
                                            anchors.centerIn: parent
                                            name: "close"
                                            size: 13
                                            color: closeBtnMouse.containsMouse ? "#FFFFFF" : Theme.textSecondary
                                            Behavior on color { ColorAnimation { duration: 130 } }
                                        }

                                        MouseArea {
                                            id: closeBtnMouse
                                            anchors.fill: parent
                                            hoverEnabled: true
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: win.close()
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Animated Page Container
            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true

                Item {
                    id: viewContainer
                    anchors.fill: parent
                    transform: Translate { id: viewTranslate; x: 0; y: 0 }

                    StackLayout {
                        anchors.fill: parent
                        currentIndex: {
                            if (win.currentSection === "skills") return 0
                            if (win.currentSection === "prompt") return 1
                            if (win.currentSection === "quota") return 2
                            return 3
                        }

                        SkillsView {
                            id: skillsView
                            platformId: win.activePlatformId
                            platformInfo: win.currentPlatformObj()
                            allPlatforms: win.platforms
                            conflictDialog: globalConflictDialog
                            onToastRequested: function(kind, txt) { win.showToast(kind, txt) }
                            onSkillsMutated: {
                                win.refreshPlatforms()
                                quotaView.refreshTokenStats()
                            }
                        }

                        PromptPersonaView {
                            id: promptView
                            platformId: win.activePlatformId
                            platformInfo: win.currentPlatformObj()
                            positionOverlay: promptPosOverlay
                            modalOverlayParent: modalOverlayLayer
                            blurSourceItem: fullSceneLayer
                            onToastRequested: function(kind, txt) { win.showToast(kind, txt) }
                            onPromptMutated: quotaView.refreshTokenStats()
                        }

                        QuotaView {
                            id: quotaView
                            platformId: win.activePlatformId
                            platformInfo: win.currentPlatformObj()
                            quotaData: win.quotaData
                            refreshing: win.quotaRefreshing
                            onRefreshLiveRequested: win.refreshQuotaLive(false)
                            onToastRequested: function(kind, txt) { win.showToast(kind, txt) }
                        }

                        RagView {
                            id: ragView
                            platformId: win.activePlatformId
                            allPlatforms: win.platforms
                            modalOverlayParent: modalOverlayLayer
                            blurSourceItem: fullSceneLayer
                            onToastRequested: function(kind, txt) { win.showToast(kind, txt) }
                        }
                    }
                }
            }
        }
    }
    } // end mainWorkspaceLayer
    } // end fullSceneLayer

    // Sibling overlay host so modals inside views can blur fullSceneLayer without ancestor recursion
    Item {
        id: modalOverlayLayer
        anchors.fill: parent
        z: 100
    }

    // Bottom-Center Floating Toast (in Liquid Glass mode: real GPU shuding refraction pill over live fullSceneLayer!)
    Item {
        id: toastCard
        z: 120
        property real toastBottomMargin: -76
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: toastBottomMargin
        transformOrigin: Item.Bottom
        opacity: 0.0
        scale: 0.84
        visible: opacity > 0.01
        width: Math.min(540, toastRow.implicitWidth + 36)
        height: Math.max(40, toastRow.implicitHeight + 18)

        state: win.toastVisible ? "shown" : "hidden"
        states: [
            State {
                name: "hidden"
                PropertyChanges {
                    toastCard.toastBottomMargin: -76
                    toastCard.opacity: 0.0
                    toastCard.scale: 0.84
                }
            },
            State {
                name: "shown"
                PropertyChanges {
                    toastCard.toastBottomMargin: 22
                    toastCard.opacity: 1.0
                    toastCard.scale: 1.0
                }
            }
        ]
        transitions: [
            Transition {
                to: "shown"
                ParallelAnimation {
                    NumberAnimation {
                        property: "toastBottomMargin"
                        duration: 560
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: [0.06, 1.16, 0.16, 1.0, 1.0, 1.0]
                    }
                    NumberAnimation {
                        property: "scale"
                        duration: 560
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: [0.08, 1.10, 0.18, 1.0, 1.0, 1.0]
                    }
                    NumberAnimation {
                        property: "opacity"
                        duration: 340
                        easing.type: Easing.OutExpo
                    }
                }
            },
            Transition {
                to: "hidden"
                ParallelAnimation {
                    NumberAnimation {
                        property: "toastBottomMargin"
                        duration: 460
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: [0.70, -0.18, 0.88, 0.08, 1.0, 1.0]
                    }
                    NumberAnimation {
                        property: "scale"
                        duration: 440
                        easing.type: Easing.InQuint
                    }
                    NumberAnimation {
                        property: "opacity"
                        duration: 380
                        easing.type: Easing.InQuart
                    }
                }
            }
        ]

        readonly property color statusAccent: {
            if (win.toastKind === "error") return Theme.danger
            if (win.toastKind === "warning") return Theme.warning
            if (win.toastKind === "success") return Theme.success
            return Theme.accent
        }
        readonly property color statusSoft: {
            if (win.toastKind === "error") return Theme.dangerSoft
            if (win.toastKind === "warning") return Theme.warningSoft
            if (win.toastKind === "success") return Theme.successSoft
            return Theme.accentSoft
        }

        // Soft diffused floating shadow underneath the capsule
        Rectangle {
            anchors.fill: parent
            anchors.leftMargin: -4
            anchors.rightMargin: -4
            anchors.topMargin: 2
            anchors.bottomMargin: -6
            radius: height / 2
            color: Theme.isDark ? Qt.rgba(0, 0, 0, 0.42) : Qt.rgba(0.08, 0.14, 0.28, 0.14)
        }

        // Standard (non-Liquid Glass) toast surface
        Rectangle {
            visible: !Theme.liquidGlass
            anchors.fill: parent
            radius: height / 2
            color: Theme.tooltipBg
            border.width: 1
            border.color: toastCard.statusAccent
        }

        // Live scene capture directly underneath toast (zero idle GPU cost when toast is hidden!)
        ShaderEffectSource {
            id: toastSceneTex
            sourceItem: fullSceneLayer
            live: Theme.liquidGlass && toastCard.visible
            hideSource: false
            visible: false
        }

        // Real GPU shuding/liquid-glass refracting crystal capsule over live workspace!
        ShaderEffect {
            visible: Theme.liquidGlass && fullSceneLayer.width > 0 && fullSceneLayer.height > 0
            anchors.fill: parent

            property variant source: toastSceneTex
            property size itemSize: Qt.size(width, height)
            property real cornerRadius: height * 0.5
            property real refractStrength: 15.0
            property real dispersion: 0.24
            property real rimThickness: 11.0
            property real glassAlpha: Theme.isDark ? 0.48 : 0.54
            property real isDark: Theme.isDark ? 1.0 : 0.0
            property color tintColor: Theme.isDark ? Qt.rgba(0.11, 0.15, 0.24, 1.0) : Qt.rgba(1.0, 1.0, 1.0, 1.0)
            property color accentColor: toastCard.statusAccent
            property point uvOffset: Qt.point(
                fullSceneLayer.width > 0 ? (toastCard.x / fullSceneLayer.width) : 0.0,
                fullSceneLayer.height > 0 ? (toastCard.y / fullSceneLayer.height) : 0.0
            )
            property point uvScale: Qt.point(
                fullSceneLayer.width > 0 ? (toastCard.width / fullSceneLayer.width) : 1.0,
                fullSceneLayer.height > 0 ? (toastCard.height / fullSceneLayer.height) : 1.0
            )
            property real verticalDamp: 0.85

            fragmentShader: "qrc:/shaders/liquid_lens.frag.qsb"
        }

        RowLayout {
            id: toastRow
            anchors.centerIn: parent
            spacing: 9

            Rectangle {
                width: 22
                height: 22
                radius: 11
                color: Theme.liquidGlass ? toastCard.statusSoft : "transparent"
                IconGlyph {
                    anchors.centerIn: parent
                    name: win.toastKind === "error" || win.toastKind === "warning" ? "warning" : "check"
                    size: 13
                    color: toastCard.statusAccent
                }
            }

            Text {
                text: win.toastMessage
                font.pixelSize: 12
                font.weight: Font.DemiBold
                color: Theme.liquidGlass ? Theme.textPrimary : "#F8FAFC"
                elide: Text.ElideRight
                Layout.maximumWidth: 440
            }
        }

        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: win.toastVisible = false
        }
    }

    PromptPositionOverlay {
        id: promptPosOverlay
        blurSourceItem: fullSceneLayer
        platformId: win.activePlatformId
        onApplied: function(updatedPromptInfo) {
            promptView.promptInfo = updatedPromptInfo
            quotaView.refreshTokenStats()
            win.showToast("success", "已完成备份并将人设写入目标位置")
        }
        onReturnToEditorRequested: promptView.showEditorModal = true
        onEditedPersonaApplied: function(updatedPersona, updatedPromptInfo) {
            promptView.promptInfo = updatedPromptInfo
            promptView.refreshPersonas()
            quotaView.refreshTokenStats()
            win.showToast("success", "已保存「" + updatedPersona.name + "」并重新注入系统提示词")
        }
        onErrorOccurred: function(msg) {
            win.showToast("error", msg)
        }
    }

    ConflictDialog {
        id: globalConflictDialog
        blurSourceItem: fullSceneLayer
    }

    PersonalizationModal {
        id: personalizationModal
        z: 140
        blurSourceItem: fullSceneLayer
        onDismissRequested: open = false
    }

    } // end windowClipContainer

    // Crisp inner glass groove + outer rim highlight on the frameless rounded window shell
    Rectangle {
        anchors.fill: windowClipContainer
        radius: win.shellRadius
        color: "transparent"
        visible: win.isWindowedFrameless
        border.width: 1
        border.color: win.hasGlassBezel
            ? (Theme.isDark ? Qt.rgba(1, 1, 1, 0.24) : Qt.rgba(1, 1, 1, 0.72))
            : (Theme.isDark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(0.15, 0.22, 0.38, 0.18))
        z: 300
    }

    // 8-Direction Native Edge & Corner Resize Handles (Frameless Windowed Mode — hugs outer glass bezel!)
    Item {
        anchors.fill: windowGlassBezel
        visible: win.isWindowedFrameless
        z: 350

        readonly property int edgeSize: 8
        readonly property int cornerSize: 16

        // Edges
        MouseArea {
            anchors.left: parent.left; anchors.right: parent.right; anchors.top: parent.top
            anchors.leftMargin: parent.cornerSize; anchors.rightMargin: parent.cornerSize
            height: parent.edgeSize
            cursorShape: Qt.SizeVerCursor
            onPressed: win.startSystemResize(Qt.TopEdge)
        }
        MouseArea {
            anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
            anchors.leftMargin: parent.cornerSize; anchors.rightMargin: parent.cornerSize
            height: parent.edgeSize
            cursorShape: Qt.SizeVerCursor
            onPressed: win.startSystemResize(Qt.BottomEdge)
        }
        MouseArea {
            anchors.top: parent.top; anchors.bottom: parent.bottom; anchors.left: parent.left
            anchors.topMargin: parent.cornerSize; anchors.bottomMargin: parent.cornerSize
            width: parent.edgeSize
            cursorShape: Qt.SizeHorCursor
            onPressed: win.startSystemResize(Qt.LeftEdge)
        }
        MouseArea {
            anchors.top: parent.top; anchors.bottom: parent.bottom; anchors.right: parent.right
            anchors.topMargin: parent.cornerSize; anchors.bottomMargin: parent.cornerSize
            width: parent.edgeSize
            cursorShape: Qt.SizeHorCursor
            onPressed: win.startSystemResize(Qt.RightEdge)
        }

        // Corners
        MouseArea {
            anchors.left: parent.left; anchors.top: parent.top
            width: parent.cornerSize; height: parent.cornerSize
            cursorShape: Qt.SizeFDiagCursor
            onPressed: win.startSystemResize(Qt.TopEdge | Qt.LeftEdge)
        }
        MouseArea {
            anchors.right: parent.right; anchors.top: parent.top
            width: parent.cornerSize; height: parent.cornerSize
            cursorShape: Qt.SizeBDiagCursor
            onPressed: win.startSystemResize(Qt.TopEdge | Qt.RightEdge)
        }
        MouseArea {
            anchors.left: parent.left; anchors.bottom: parent.bottom
            width: parent.cornerSize; height: parent.cornerSize
            cursorShape: Qt.SizeBDiagCursor
            onPressed: win.startSystemResize(Qt.BottomEdge | Qt.LeftEdge)
        }
        MouseArea {
            anchors.right: parent.right; anchors.bottom: parent.bottom
            width: parent.cornerSize; height: parent.cornerSize
            cursorShape: Qt.SizeFDiagCursor
            onPressed: win.startSystemResize(Qt.BottomEdge | Qt.RightEdge)
        }
    }
}
