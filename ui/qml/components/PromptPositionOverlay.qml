import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import QtQuick.Effects
import AgentManage

Item {
    id: root
    anchors.fill: parent
    visible: false
    z: 110

    property Item blurSourceItem: null
    property string platformId: "antigravity"
    property var personaCard: null
    property var promptInfo: ({})

    // Mode: "pick_apply" | "edit_reapply"
    property string overlayMode: "pick_apply"
    property var pendingDraft: null
    property string reapplyAnchor: "top"
    property string reapplyMode: "anchor"

    // Stage: "pick" | "diff"
    property string stage: "pick"
    property int stageDir: 1
    property int selectedLine: 0
    property int defaultLine: 0
    property var cleanLines: []
    property var diffData: null
    property bool syncingScroll: false

    signal applied(var updatedPromptInfo)
    signal returnToEditorRequested()
    signal editedPersonaApplied(var updatedPersona, var updatedPromptInfo)
    signal errorOccurred(string message)

    function openForPersona(card, info) {
        exitAnim.stop()
        overlayMode = "pick_apply"
        pendingDraft = null
        personaCard = card
        promptInfo = info || {}
        cleanLines = (info && info.clean_lines) ? info.clean_lines : []
        defaultLine = (info && info.default_insert_line !== undefined) ? Number(info.default_insert_line) : 0

        if (info && info.current_insert_line !== undefined && info.current_insert_line !== null) {
            selectedLine = Math.max(0, Math.min(Number(info.current_insert_line), cleanLines.length))
        } else {
            selectedLine = defaultLine
        }

        stage = "pick"
        stageDir = 1
        stageContainer.opacity = 1.0
        stageTranslate.x = 0
        diffData = null
        visible = true
        enterAnim.restart()

        Qt.callLater(function() {
            if (cleanLines.length > 0) {
                pickList.positionViewAtIndex(Math.min(selectedLine, cleanLines.length - 1), ListView.Center)
            }
        })
    }

    function openDiffForEditedPersona(draft, anchor, mode, info) {
        var effAnchor = anchor && anchor.length > 0 ? anchor : "top"
        var effMode = mode && mode.length > 0 ? mode : "anchor"
        var res = Core.callCore("preview_persona_draft_diff", {
            "platform": platformId,
            "draft": draft,
            "anchor": effAnchor,
            "mode": effMode
        })
        if (!res.ok || !res.data) {
            errorOccurred((res.error && res.error.message) ? res.error.message : "预览人设改动对比失败")
            return false
        }

        exitAnim.stop()
        overlayMode = "edit_reapply"
        pendingDraft = draft
        reapplyAnchor = effAnchor
        reapplyMode = effMode
        personaCard = draft
        promptInfo = info || {}
        diffData = res.data
        stage = "diff"
        stageDir = 1
        stageContainer.opacity = 1.0
        stageTranslate.x = 0
        visible = true
        enterAnim.restart()

        Qt.callLater(function() {
            if (diffData.before_lines && diffData.before_lines.length > 0) {
                var bIdx = Math.min(Number(diffData.before_marker_line || 0), diffData.before_lines.length - 1)
                beforeList.positionViewAtIndex(Math.max(0, bIdx), ListView.Center)
            }
            if (diffData.after_lines && diffData.after_lines.length > 0) {
                var aIdx = Math.min(Number(diffData.after_marker_line || 0), diffData.after_lines.length - 1)
                afterList.positionViewAtIndex(Math.max(0, aIdx), ListView.Center)
            }
        })
        return true
    }

    function closeOverlay() {
        if (!visible) return
        enterAnim.stop()
        exitAnim.restart()
    }

    function loadDiffPreview() {
        if (!personaCard) return
        var res = Core.callCore("preview_persona_diff", {
            "platform": platformId,
            "persona_id": personaCard.id,
            "anchor": "line:" + selectedLine,
            "mode": "anchor"
        })
        if (res.ok && res.data) {
            stageDir = 1
            diffData = res.data
            stage = "diff"
            stageEnterAnim.restart()
            Qt.callLater(function() {
                if (diffData.before_lines && diffData.before_lines.length > 0) {
                    var bIdx = Math.min(Number(diffData.before_marker_line || 0), diffData.before_lines.length - 1)
                    beforeList.positionViewAtIndex(Math.max(0, bIdx), ListView.Center)
                }
                if (diffData.after_lines && diffData.after_lines.length > 0) {
                    var aIdx = Math.min(Number(diffData.after_marker_line || 0), diffData.after_lines.length - 1)
                    afterList.positionViewAtIndex(Math.max(0, aIdx), ListView.Center)
                }
            })
        }
    }

    function commitApply() {
        if (overlayMode === "edit_reapply") {
            if (!pendingDraft) return
            var saveRes = Core.callCore("save_and_reapply_persona", {
                "platform": platformId,
                "draft": pendingDraft,
                "anchor": reapplyAnchor,
                "mode": reapplyMode
            })
            if (saveRes.ok && saveRes.data) {
                var p = saveRes.data.persona
                var pi = saveRes.data.prompt_info
                closeOverlay()
                editedPersonaApplied(p, pi)
            } else {
                errorOccurred((saveRes.error && saveRes.error.message) ? saveRes.error.message : "保存并重新注入失败")
            }
            return
        }

        if (!personaCard) return
        var res = Core.callCore("apply_persona", {
            "platform": platformId,
            "persona_id": personaCard.id,
            "anchor": "line:" + selectedLine,
            "mode": "anchor"
        })
        if (res.ok && res.data) {
            var updated = res.data
            closeOverlay()
            applied(updated)
        } else if (res.error) {
            errorOccurred(res.error.message)
        }
    }

    property real modalScale: 0.96
    property real modalOpacity: 0.0

    ParallelAnimation {
        id: enterAnim
        NumberAnimation { target: root; property: "modalOpacity"; from: 0.0; to: 1.0; duration: 220; easing.type: Easing.OutCubic }
        NumberAnimation { target: root; property: "modalScale"; from: 0.96; to: 1.0; duration: 220; easing.type: Easing.OutCubic }
    }

    ParallelAnimation {
        id: exitAnim
        NumberAnimation { target: root; property: "modalOpacity"; to: 0.0; duration: 170; easing.type: Easing.InCubic }
        NumberAnimation { target: root; property: "modalScale"; to: 0.96; duration: 170; easing.type: Easing.InCubic }
        onFinished: {
            root.visible = false
            root.diffData = null
        }
    }

    ParallelAnimation {
        id: stageEnterAnim
        NumberAnimation { target: stageContainer; property: "opacity"; from: 0.25; to: 1.0; duration: 220; easing.type: Easing.OutCubic }
        NumberAnimation { target: stageTranslate; property: "x"; from: root.stageDir * 18; to: 0; duration: 220; easing.type: Easing.OutCubic }
    }

    // Real 1:1 pixel-aligned blurred backdrop via QtQuick.Effects MultiEffect
    MultiEffect {
        anchors.fill: parent
        source: root.blurSourceItem
        visible: root.visible && root.blurSourceItem !== null
        autoPaddingEnabled: false
        blurEnabled: true
        blur: 0.72
        blurMax: 32
        opacity: root.modalOpacity
    }

    // Dim frosted scrim
    Rectangle {
        anchors.fill: parent
        color: Theme.modalBackdropScrim
        opacity: root.modalOpacity
        MouseArea {
            anchors.fill: parent
            onClicked: {} // Block clicks through to background
        }
    }

    // Main Frosted Sub-Window (soft shadow + frosted rim plate + solid window body)
    Item {
        anchors.fill: parent
        opacity: root.modalOpacity
        scale: root.modalScale

        Rectangle {
            anchors.fill: overlayRim
            anchors.margins: -8
            radius: 29
            color: Theme.isDark ? Qt.rgba(0, 0, 0, 0.34) : Qt.rgba(0.06, 0.10, 0.22, 0.11)
        }

        Rectangle {
            id: overlayRim
            anchors.fill: overlayWindow
            anchors.margins: -7
            radius: 24
            color: Theme.modalRimFill
            border.width: 1
            border.color: Theme.modalRimBorder
        }

        Rectangle {
            id: overlayWindow
            anchors.centerIn: parent
            width: Math.min(1060, parent.width - 44)
            height: Math.min(720, parent.height - 44)
            radius: 18
            color: Theme.modalSurface
            border.width: 1
            border.color: Theme.modalInnerBorder
            clip: true

            MouseArea {
                anchors.fill: parent
                onClicked: {}
            }

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 18
                spacing: 12

            // Top Header Bar
            RowLayout {
                Layout.fillWidth: true
                spacing: 10

                Rectangle {
                    width: 34; height: 34; radius: 10
                    color: root.stage === "pick" ? Theme.successSoft : Theme.warningSoft
                    IconGlyph {
                        anchors.centerIn: parent
                        name: root.stage === "pick" ? "persona" : "code"
                        size: 17
                        color: root.stage === "pick" ? Theme.success : Theme.warning
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    Text {
                        text: {
                            if (root.overlayMode === "edit_reapply") {
                                return "确认人设修改并重新注入 · " + (root.personaCard ? root.personaCard.name : "")
                            }
                            return root.stage === "pick"
                                ? ("选择注入位置 · " + (root.personaCard ? root.personaCard.name : ""))
                                : ("二次确认改动对比 · " + (root.personaCard ? root.personaCard.name : ""))
                        }
                        font.pixelSize: 15
                        font.bold: true
                        color: Theme.textPrimary
                    }
                    Text {
                        text: root.stage === "pick"
                            ? ("目标文件: " + (root.promptInfo.prompt_path || "") + "  |  当前选中: 第 " + root.selectedLine + " 行之前" + (root.selectedLine === 0 ? " (Rule 0 顶部)" : ""))
                            : "左侧为修改前（绿色高亮原注入/插入线），右侧为修改后（黄色高亮新注入区域），确认后自动备份并写入"
                        font.pixelSize: 11
                        color: Theme.textSecondary
                        elide: Text.ElideMiddle
                        Layout.fillWidth: true
                    }
                }

                SoftButton {
                    visible: root.stage === "pick"
                    text: "恢复默认位置"
                    iconName: "backup"
                    variant: "secondary"
                    fontSize: 11
                    onClicked: {
                        root.selectedLine = root.defaultLine
                        if (root.cleanLines.length > 0) {
                            pickList.positionViewAtIndex(0, ListView.Beginning)
                        }
                    }
                }

                SoftButton {
                    visible: root.stage === "diff"
                    text: root.overlayMode === "edit_reapply" ? "返回继续编辑" : "返回调整位置"
                    variant: "secondary"
                    fontSize: 11
                    onClicked: {
                        if (root.overlayMode === "edit_reapply") {
                            root.closeOverlay()
                            root.returnToEditorRequested()
                        } else {
                            root.stageDir = -1
                            root.stage = "pick"
                            stageEnterAnim.restart()
                        }
                    }
                }

                SoftButton {
                    text: "取消修改"
                    variant: "ghost"
                    fontSize: 11
                    onClicked: root.closeOverlay()
                }

                SoftButton {
                    visible: root.stage === "pick"
                    text: "完成修改 (预览对比)"
                    iconName: "check"
                    variant: "primary"
                    fontSize: 12
                    onClicked: root.loadDiffPreview()
                }

                SoftButton {
                    visible: root.stage === "diff"
                    text: root.overlayMode === "edit_reapply" ? "确认保存并重新注入" : "确认并写入修改"
                    iconName: "check"
                    variant: "success"
                    fontSize: 12
                    onClicked: root.commitApply()
                }
            }

            // Animated Stage Switch Container (Stage 1 Pick <-> Stage 2 Diff)
            Item {
                id: stageContainer
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                transform: Translate { id: stageTranslate; x: 0 }

                ColumnLayout {
                    anchors.fill: parent
                    spacing: 12

            // Stage 1 banner when persona is currently injected
            Rectangle {
                visible: root.stage === "pick" && root.promptInfo.current_insert_line !== undefined && root.promptInfo.current_insert_line !== null
                Layout.fillWidth: true
                implicitHeight: 34
                radius: 10
                color: Theme.successSoft
                border.width: 1
                border.color: Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.4)

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: 8
                    IconGlyph { name: "check"; size: 14; color: Theme.success }
                    Text {
                        text: "当前文件已有生效人设「" + ((root.promptInfo.active_persona && root.promptInfo.active_persona.persona_name) ? root.promptInfo.active_persona.persona_name : "已注入") + "」，位于第 " + Number(root.promptInfo.current_insert_line || 0) + " 行槽位（下方已用绿色高亮标出）"
                        font.pixelSize: 11
                        font.weight: Font.Medium
                        color: Theme.textPrimary
                        Layout.fillWidth: true
                        elide: Text.ElideRight
                    }
                    SoftButton {
                        text: "跳转到当前位置"
                        variant: "ghost"
                        fontSize: 11
                        horizontalPadding: 8
                        verticalPadding: 2
                        onClicked: {
                            var cur = Number(root.promptInfo.current_insert_line || 0)
                            root.selectedLine = cur
                            if (root.cleanLines.length > 0) {
                                pickList.positionViewAtIndex(Math.min(cur, root.cleanLines.length - 1), ListView.Center)
                            }
                        }
                    }
                }
            }

            // STAGE 1: Interactive Markdown Line Picker + Draggable Green Arrow & Dashed Line
            Rectangle {
                visible: root.stage === "pick"
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 12
                color: Theme.inputBg
                border.width: 1
                border.color: Theme.hairline
                clip: true

                ListView {
                    id: pickList
                    anchors.fill: parent
                    anchors.margins: 8
                    topMargin: 12
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    // +1 trailing virtual slot so user can also insert at file end
                    model: (root.cleanLines ? root.cleanLines.length : 0) + 1
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    readonly property int rowH: 27

                    delegate: Item {
                        id: lineItem
                        width: pickList.width - 8
                        height: pickList.rowH
                        property int lineIdx: index
                        property bool isLastEndSlot: index === root.cleanLines.length
                        property bool isExistingHere: root.promptInfo.current_insert_line !== undefined && root.promptInfo.current_insert_line !== null && Number(root.promptInfo.current_insert_line) === index
                        property bool isSelectedHere: root.selectedLine === index

                        // Soft green highlight when existing persona sits at this slot
                        Rectangle {
                            anchors.fill: parent
                            radius: 5
                            color: lineItem.isExistingHere
                                ? Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.16)
                                : (lineHover.containsMouse ? Theme.accentSoft : Theme.navIdle)
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 36
                            anchors.rightMargin: 10
                            spacing: 10

                            Text {
                                Layout.preferredWidth: 34
                                horizontalAlignment: Text.AlignRight
                                text: lineItem.isLastEndSlot ? "END" : String(index + 1)
                                font.family: "Cascadia Mono"
                                font.pixelSize: 10
                                color: lineItem.isSelectedHere ? Theme.success : Theme.textMuted
                            }

                            Text {
                                Layout.fillWidth: true
                                text: lineItem.isLastEndSlot
                                    ? "── 文件末尾（追加到所有内容之后）──"
                                    : (root.cleanLines[index] || " ")
                                font.family: "Cascadia Mono"
                                font.pixelSize: 12
                                font.bold: !lineItem.isLastEndSlot && (root.cleanLines[index] || "").trim().startsWith("#")
                                color: lineItem.isLastEndSlot ? Theme.textMuted : Theme.textPrimary
                                elide: Text.ElideRight
                            }
                        }

                        MouseArea {
                            id: lineHover
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.selectedLine = index
                        }

                        // Green dashed line & draggable green arrow handle at the top edge of this slot
                        Item {
                            visible: lineItem.isSelectedHere
                            anchors.left: parent.left
                            anchors.right: parent.right
                            y: -1
                            height: 22
                            z: 10

                            Canvas {
                                anchors.left: arrowPill.right
                                anchors.right: parent.right
                                anchors.leftMargin: 4
                                y: 0
                                height: 4
                                onWidthChanged: requestPaint()
                                onPaint: {
                                    var ctx = getContext("2d")
                                    ctx.reset()
                                    ctx.strokeStyle = Theme.success.toString()
                                    ctx.lineWidth = 2
                                    ctx.setLineDash([6, 4])
                                    ctx.beginPath()
                                    ctx.moveTo(0, 1.5)
                                    ctx.lineTo(width, 1.5)
                                    ctx.stroke()
                                }
                            }

                            Rectangle {
                                id: arrowPill
                                x: 4
                                y: -9
                                width: 32
                                height: 20
                                radius: 10
                                color: Theme.success
                                border.width: 1
                                border.color: "#FFFFFF"

                                Text {
                                    anchors.centerIn: parent
                                    text: "➜"
                                    font.pixelSize: 11
                                    font.bold: true
                                    color: "#FFFFFF"
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    preventStealing: true
                                    cursorShape: Qt.SizeVerCursor
                                    property real pressSceneY: 0
                                    property int pressStartLine: 0
                                    onPressed: function(mouse) {
                                        pressSceneY = arrowPill.mapToItem(pickList, mouse.x, mouse.y).y
                                        pressStartLine = root.selectedLine
                                    }
                                    onPositionChanged: function(mouse) {
                                        if (!pressed) return
                                        var curY = arrowPill.mapToItem(pickList, mouse.x, mouse.y).y
                                        var deltaLines = Math.round((curY - pressSceneY) / pickList.rowH)
                                        var next = Math.max(0, Math.min(root.cleanLines.length, pressStartLine + deltaLines))
                                        if (next !== root.selectedLine) {
                                            root.selectedLine = next
                                        }
                                        // Smooth edge auto-scroll during drag
                                        if (curY < 32 && pickList.contentY > 0) {
                                            pickList.contentY = Math.max(0, pickList.contentY - 12)
                                        } else if (curY > pickList.height - 32) {
                                            var maxY = Math.max(0, pickList.contentHeight - pickList.height)
                                            pickList.contentY = Math.min(maxY, pickList.contentY + 12)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // STAGE 2: Side-by-Side Before (Green) / After (Yellow) Diff Confirmation
            RowLayout {
                visible: root.stage === "diff"
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 12

                // LEFT: BEFORE (Green highlight + Green Arrow Dashed Line)
                GlassCard {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    cornerRadius: 12
                    customFill: Theme.inputBg

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            Rectangle { width: 9; height: 9; radius: 5; color: Theme.success }
                            Text {
                                text: "修改前 (原文件对照)"
                                font.pixelSize: 12; font.bold: true; color: Theme.success
                            }
                            Item { Layout.fillWidth: true }
                            Text {
                                text: (root.diffData && root.diffData.before_highlight_start !== null && root.diffData.before_highlight_start !== undefined)
                                    ? "绿框标出原人设位置"
                                    : ("绿线标出插入点 (第 " + (root.diffData ? root.diffData.before_marker_line : 0) + " 行)")
                                font.pixelSize: 10; color: Theme.textMuted
                            }
                        }

                        ListView {
                            id: beforeList
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            boundsBehavior: Flickable.StopAtBounds
                            model: (root.diffData && root.diffData.before_lines) ? root.diffData.before_lines : []
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                            onContentYChanged: {
                                if (!root.syncingScroll && root.stage === "diff") {
                                    root.syncingScroll = true
                                    var maxA = Math.max(0, afterList.contentHeight - afterList.height)
                                    afterList.contentY = Math.min(maxA, contentY)
                                    root.syncingScroll = false
                                }
                            }

                            delegate: Item {
                                width: beforeList.width - 8
                                height: 24
                                property bool inGreenHighlight: {
                                    if (!root.diffData) return false
                                    var s = root.diffData.before_highlight_start
                                    var e = root.diffData.before_highlight_end
                                    return s !== null && s !== undefined && e !== null && e !== undefined && index >= s && index < e
                                }
                                property bool hasGreenMarker: root.diffData && Number(root.diffData.before_marker_line) === index

                                Rectangle {
                                    anchors.fill: parent
                                    radius: 4
                                    color: inGreenHighlight ? Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.22) : Theme.navIdle
                                }

                                // Green arrow + dashed marker at insertion point
                                Item {
                                    visible: hasGreenMarker
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    y: 0
                                    height: 4
                                    z: 5
                                    Canvas {
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.leftMargin: 22
                                        height: 3
                                        onWidthChanged: requestPaint()
                                        onPaint: {
                                            var ctx = getContext("2d")
                                            ctx.reset()
                                            ctx.strokeStyle = Theme.success.toString()
                                            ctx.lineWidth = 2
                                            ctx.setLineDash([5, 3])
                                            ctx.beginPath()
                                            ctx.moveTo(0, 1.5)
                                            ctx.lineTo(width, 1.5)
                                            ctx.stroke()
                                        }
                                    }
                                    Rectangle {
                                        x: 2; y: -7; width: 18; height: 15; radius: 7
                                        color: Theme.success
                                        Text { anchors.centerIn: parent; text: "➜"; font.pixelSize: 9; color: "#FFFFFF" }
                                    }
                                }

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 24
                                    anchors.rightMargin: 6
                                    spacing: 8
                                    Text {
                                        Layout.preferredWidth: 28
                                        horizontalAlignment: Text.AlignRight
                                        text: String(index + 1)
                                        font.family: "Cascadia Mono"; font.pixelSize: 10
                                        color: inGreenHighlight ? Theme.success : Theme.textMuted
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: modelData
                                        font.family: "Cascadia Mono"; font.pixelSize: 11
                                        color: Theme.textPrimary
                                        elide: Text.ElideRight
                                    }
                                }
                            }
                        }
                    }
                }

                // RIGHT: AFTER (Yellow highlight + Yellow Arrow Dashed Line)
                GlassCard {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    cornerRadius: 12
                    customFill: Theme.inputBg

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            Rectangle { width: 9; height: 9; radius: 5; color: Theme.warning }
                            Text {
                                text: "修改后 (待写入内容预览)"
                                font.pixelSize: 12; font.bold: true; color: Theme.warning
                            }
                            Item { Layout.fillWidth: true }
                            Text {
                                text: root.diffData ? ("黄框标出写入人设区块 (共 " + (root.diffData.after_highlight_end - root.diffData.after_highlight_start) + " 行)") : ""
                                font.pixelSize: 10; color: Theme.textMuted
                            }
                        }

                        ListView {
                            id: afterList
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            boundsBehavior: Flickable.StopAtBounds
                            model: (root.diffData && root.diffData.after_lines) ? root.diffData.after_lines : []
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                            onContentYChanged: {
                                if (!root.syncingScroll && root.stage === "diff") {
                                    root.syncingScroll = true
                                    var maxB = Math.max(0, beforeList.contentHeight - beforeList.height)
                                    beforeList.contentY = Math.min(maxB, contentY)
                                    root.syncingScroll = false
                                }
                            }

                            delegate: Item {
                                width: afterList.width - 8
                                height: 24
                                property bool inYellowHighlight: {
                                    if (!root.diffData) return false
                                    return index >= Number(root.diffData.after_highlight_start) && index < Number(root.diffData.after_highlight_end)
                                }
                                property bool hasYellowMarker: root.diffData && Number(root.diffData.after_marker_line) === index

                                Rectangle {
                                    anchors.fill: parent
                                    radius: 4
                                    color: inYellowHighlight ? Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.24) : Theme.navIdle
                                }

                                // Yellow arrow + dashed marker at start of injected persona block
                                Item {
                                    visible: hasYellowMarker
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    y: 0
                                    height: 4
                                    z: 5
                                    Canvas {
                                        anchors.left: parent.left
                                        anchors.right: parent.right
                                        anchors.leftMargin: 22
                                        height: 3
                                        onWidthChanged: requestPaint()
                                        onPaint: {
                                            var ctx = getContext("2d")
                                            ctx.reset()
                                            ctx.strokeStyle = Theme.warning.toString()
                                            ctx.lineWidth = 2
                                            ctx.setLineDash([5, 3])
                                            ctx.beginPath()
                                            ctx.moveTo(0, 1.5)
                                            ctx.lineTo(width, 1.5)
                                            ctx.stroke()
                                        }
                                    }
                                    Rectangle {
                                        x: 2; y: -7; width: 18; height: 15; radius: 7
                                        color: Theme.warning
                                        Text { anchors.centerIn: parent; text: "➜"; font.pixelSize: 9; color: "#FFFFFF" }
                                    }
                                }

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 24
                                    anchors.rightMargin: 6
                                    spacing: 8
                                    Text {
                                        Layout.preferredWidth: 28
                                        horizontalAlignment: Text.AlignRight
                                        text: String(index + 1)
                                        font.family: "Cascadia Mono"; font.pixelSize: 10
                                        color: inYellowHighlight ? Theme.warning : Theme.textMuted
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: modelData
                                        font.family: "Cascadia Mono"; font.pixelSize: 11
                                        color: Theme.textPrimary
                                        elide: Text.ElideRight
                                    }
                                }
                            }
                        }
                    }
                }
            }
                }
            }
        }
        }
    }
}
