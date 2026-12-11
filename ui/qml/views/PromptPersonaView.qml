import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import AgentManage

Item {
    id: root
    property string platformId: "antigravity"
    property var platformInfo: ({})
    property var positionOverlay: null
    property Item modalOverlayParent: null
    property Item blurSourceItem: null
    signal toastRequested(string kind, string text)
    signal promptMutated()

    property var promptInfo: ({})
    property var personas: []
    property var backups: []
    property int selectedAnchorIdx: 0
    property bool showBackupsModal: false
    property bool showPromptPreviewModal: false
    property bool showEditorModal: false
    property bool showConfirmModal: false

    // Secondary confirmation dialog state
    property string confirmTitle: ""
    property string confirmMessage: ""
    property string confirmButtonText: "确认"
    property string confirmVariant: "danger"
    property var pendingConfirmAction: null

    // Snapshot batch selection state
    property var selectedBackupIds: ({})
    property int selectedBackupCount: 0

    // Editor fields
    property string editId: ""
    property string editName: ""
    property string editSummary: ""
    property string editRoleName: ""
    property string editBasePersona: ""
    property string editReplyRules: ""
    property string editToneStyle: ""
    property string editConstraints: ""
    property string editTags: ""
    property var editExtraSections: []
    property string livePreviewMd: ""

    function refreshAll() {
        refreshPromptInfo()
        refreshPersonas()
    }

    function refreshPromptInfo() {
        var res = Core.callCore("get_prompt_info", { "platform": platformId })
        if (res.ok) {
            promptInfo = res.data || {}
            var anchors = promptInfo.anchors || []
            if (selectedAnchorIdx >= anchors.length) selectedAnchorIdx = 0
            if (promptInfo.active_persona && promptInfo.active_persona.anchor) {
                for (var i = 0; i < anchors.length; i++) {
                    if (anchors[i].id === promptInfo.active_persona.anchor) {
                        selectedAnchorIdx = i
                        break
                    }
                }
            }
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function refreshPersonas() {
        var res = Core.callCore("list_personas", {})
        if (res.ok) personas = res.data || []
        else if (res.error) toastRequested("error", res.error.message)
    }

    function refreshBackups() {
        var res = Core.callCore("list_prompt_backups", { "platform": platformId })
        if (res.ok) {
            backups = res.data || []
            clearBackupSelection()
            showBackupsModal = true
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function openConfirm(title, message, btnText, variant, callback) {
        confirmTitle = title
        confirmMessage = message
        confirmButtonText = btnText || "确认"
        confirmVariant = variant || "danger"
        pendingConfirmAction = callback
        showConfirmModal = true
    }

    function closeConfirm() {
        showConfirmModal = false
        pendingConfirmAction = null
    }

    function clearBackupSelection() {
        selectedBackupIds = ({})
        selectedBackupCount = 0
    }

    function isBackupSelected(id) {
        return Boolean(selectedBackupIds && selectedBackupIds[id] === true)
    }

    function toggleBackupSelected(id) {
        var next = Object.assign({}, selectedBackupIds)
        if (next[id] === true) {
            delete next[id]
        } else {
            next[id] = true
        }
        selectedBackupIds = next
        var count = 0
        for (var k in next) {
            if (Object.prototype.hasOwnProperty.call(next, k) && next[k] === true) count++
        }
        selectedBackupCount = count
    }

    function snapshotIds() {
        var out = []
        for (var i = 0; i < backups.length; i++) {
            if (backups[i].kind === "snapshot") out.push(backups[i].id)
        }
        return out
    }

    function selectedSnapshotIdList() {
        var out = []
        var snaps = snapshotIds()
        for (var i = 0; i < snaps.length; i++) {
            if (isBackupSelected(snaps[i])) out.push(snaps[i])
        }
        return out
    }

    function toggleSelectAllSnapshots() {
        var snaps = snapshotIds()
        if (snaps.length === 0) return
        if (selectedBackupCount >= snaps.length) {
            clearBackupSelection()
            return
        }
        var next = ({})
        for (var i = 0; i < snaps.length; i++) {
            next[snaps[i]] = true
        }
        selectedBackupIds = next
        selectedBackupCount = snaps.length
    }

    function executeDeleteBackups(ids) {
        if (!ids || ids.length === 0) return
        var res = Core.callCore("delete_prompt_backups", {
            "platform": platformId,
            "backup_ids": ids
        })
        if (res.ok && res.data) {
            clearBackupSelection()
            var listRes = Core.callCore("list_prompt_backups", { "platform": platformId })
            if (listRes.ok) backups = listRes.data || []
            var cnt = (res.data.deleted_ids || []).length
            toastRequested("info", "已删除 " + cnt + " 份快照备份")
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function currentAnchorObj() {
        var anchors = promptInfo.anchors || []
        if (anchors.length === 0) return { "id": "top", "mode": "anchor" }
        var idx = Math.max(0, Math.min(selectedAnchorIdx, anchors.length - 1))
        return anchors[idx]
    }

    function openPositionPicker(card) {
        if (!positionOverlay) {
            applyPersonaCard(card)
            return
        }
        refreshPromptInfo()
        positionOverlay.openForPersona(card, promptInfo)
    }

    function applyPersonaCard(card) {
        var anchor = currentAnchorObj()
        var res = Core.callCore("apply_persona", {
            "platform": platformId,
            "persona_id": card.id,
            "anchor": anchor.id,
            "mode": anchor.mode || "anchor"
        })
        if (res.ok) {
            promptInfo = res.data
            promptMutated()
            toastRequested("success", "已自动备份原版并注入「" + card.name + "」")
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function openEditor(card) {
        if (card) {
            editId = card.id || ""
            editName = card.name || ""
            editSummary = card.summary || ""
            editRoleName = card.role_name || ""
            editBasePersona = card.base_persona || ""
            editReplyRules = card.reply_rules || ""
            editToneStyle = card.tone_style || ""
            editConstraints = card.constraints || ""
            editTags = (card.tags || []).join(", ")
            editExtraSections = JSON.parse(JSON.stringify(card.extra_sections || []))
        } else {
            editId = ""
            editName = ""
            editSummary = ""
            editRoleName = ""
            editBasePersona = ""
            editReplyRules = ""
            editToneStyle = ""
            editConstraints = ""
            editTags = ""
            editExtraSections = []
        }
        updateLivePreview()
        showEditorModal = true
    }

    function buildDraft() {
        var tagArr = []
        var rawTags = editTags.split(",")
        for (var i = 0; i < rawTags.length; i++) {
            var t = rawTags[i].trim()
            if (t.length > 0) tagArr.push(t)
        }
        return {
            "id": editId.length > 0 ? editId : null,
            "name": editName,
            "summary": editSummary,
            "role_name": editRoleName,
            "base_persona": editBasePersona,
            "reply_rules": editReplyRules,
            "tone_style": editToneStyle,
            "constraints": editConstraints,
            "extra_sections": editExtraSections,
            "tags": tagArr
        }
    }

    function updateLivePreview() {
        var res = Core.callCore("preview_persona_markdown", { "draft": buildDraft() })
        if (res.ok && res.data) livePreviewMd = res.data.markdown || ""
    }

    onPlatformIdChanged: refreshAll()
    Component.onCompleted: refreshAll()

    ColumnLayout {
        anchors.fill: parent
        spacing: 10

        // 1. Collapsible System Prompt Settings & Backup Drawer (collapsed by default)
        CollapsibleSection {
            Layout.fillWidth: true
            title: "系统提示词与备份配置"
            subtitle: promptInfo.prompt_path || "未定位"
            badgeText: promptInfo.has_baseline ? "基线已保护" : (promptInfo.is_custom_path ? "自定义路径" : "待首次备份")
            iconName: "backup"
            expanded: false

            headerActions: [
                IconButton {
                    iconName: "eye"
                    tooltip: "预览系统提示词原文"
                    variant: "secondary"
                    buttonSize: 28
                    onClicked: {
                        refreshPromptInfo()
                        showPromptPreviewModal = true
                    }
                },
                IconButton {
                    iconName: "backup"
                    tooltip: "立即创建快照备份"
                    variant: "secondary"
                    buttonSize: 28
                    enabled: promptInfo.exists === true
                    onClicked: {
                        var res = Core.callCore("create_prompt_backup", { "platform": platformId, "reason": "gui_manual" })
                        if (res.ok) toastRequested("success", "已创建快照: " + res.data.filename)
                        else if (res.error) toastRequested("error", res.error.message)
                    }
                },
                SoftButton {
                    text: "备份管理"
                    iconName: "history"
                    variant: "primary"
                    fontSize: 11
                    horizontalPadding: 10
                    verticalPadding: 4
                    onClicked: refreshBackups()
                }
            ]

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: 32
                    radius: 9
                    color: Theme.inputBg
                    border.width: 1
                    border.color: Theme.hairline
                    Text {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        verticalAlignment: Text.AlignVCenter
                        text: promptInfo.prompt_path || "未定位"
                        font.pixelSize: 12
                        color: promptInfo.exists ? Theme.textPrimary : Theme.warning
                        elide: Text.ElideMiddle
                    }
                }
                SoftButton {
                    text: "浏览 .md"
                    iconName: "folder"
                    variant: "secondary"
                    fontSize: 11
                    enabled: platformInfo.write_supported === true
                    onClicked: {
                        var p = Core.pickFile("选择系统提示词 Markdown 文件", "Markdown 文件 (*.md *.markdown)", promptInfo.prompt_path || "")
                        if (p && p.length > 0) {
                            var res = Core.callCore("set_custom_prompt_path", { "platform": platformId, "custom_path": p })
                            if (res.ok) {
                                promptInfo = res.data
                                toastRequested("success", "已切换目标系统提示词路径")
                            } else if (res.error) {
                                toastRequested("error", res.error.message)
                            }
                        }
                    }
                }
                SoftButton {
                    visible: promptInfo.is_custom_path === true
                    text: "恢复默认"
                    variant: "ghost"
                    fontSize: 11
                    enabled: platformInfo.write_supported === true
                    onClicked: {
                        var res = Core.callCore("set_custom_prompt_path", { "platform": platformId, "custom_path": "" })
                        if (res.ok) {
                            promptInfo = res.data
                            toastRequested("info", "已恢复默认路径")
                        }
                    }
                }
                IconButton {
                    iconName: "folder"
                    tooltip: "在资源管理器中打开目标文件"
                    variant: "ghost"
                    onClicked: Core.openInExplorer(promptInfo.prompt_path || "")
                }
            }
        }

        // 2. Compact Injection Bar & Persona Toolbar
        GlassCard {
            Layout.fillWidth: true
            implicitHeight: barRow.implicitHeight + 16
            cornerRadius: 13

            RowLayout {
                id: barRow
                anchors.fill: parent
                anchors.margins: 8
                spacing: 8

                Text {
                    text: "注入槽位"
                    font.pixelSize: 12
                    font.weight: Font.Medium
                    color: Theme.textSecondary
                }

                Rectangle {
                    radius: 9
                    color: Theme.inputBg
                    border.width: 1
                    border.color: Theme.inputBorder
                    implicitHeight: 32
                    implicitWidth: posLbl.implicitWidth + 20
                    Text {
                        id: posLbl
                        anchors.centerIn: parent
                        text: (promptInfo.current_insert_line !== undefined && promptInfo.current_insert_line !== null)
                            ? ("当前在第 " + Number(promptInfo.current_insert_line) + " 行槽位")
                            : "默认第 0 行 (Rule 0 顶部)"
                        font.pixelSize: 12
                        color: Theme.textPrimary
                    }
                }

                SoftButton {
                    text: "选择位置"
                    iconName: "edit"
                    variant: "secondary"
                    fontSize: 11
                    enabled: platformInfo.write_supported === true && root.personas.length > 0
                    onClicked: {
                        var targetCard = null
                        if (promptInfo.active_persona) {
                            for (var i = 0; i < root.personas.length; i++) {
                                if (root.personas[i].id === promptInfo.active_persona.persona_id) {
                                    targetCard = root.personas[i]
                                    break
                                }
                            }
                        }
                        if (!targetCard && root.personas.length > 0) targetCard = root.personas[0]
                        if (targetCard) root.openPositionPicker(targetCard)
                    }
                }

                Rectangle {
                    visible: promptInfo.active_persona !== undefined && promptInfo.active_persona !== null
                    radius: 999
                    color: Theme.successSoft
                    implicitHeight: 26
                    implicitWidth: actRow.implicitWidth + 16
                    RowLayout {
                        id: actRow
                        anchors.centerIn: parent
                        spacing: 6
                        IconGlyph { name: "check"; size: 12; color: Theme.success }
                        Text {
                            text: promptInfo.active_persona ? ("已注入：" + promptInfo.active_persona.persona_name) : ""
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                            color: Theme.success
                        }
                    }
                }

                IconButton {
                    visible: (promptInfo.active_persona !== undefined && promptInfo.active_persona !== null) || promptInfo.injected_in_file === true
                    iconName: "close"
                    tooltip: "卸载当前人设区块"
                    variant: "danger"
                    buttonSize: 28
                    enabled: platformInfo.write_supported === true
                    onClicked: {
                        var res = Core.callCore("clear_persona", { "platform": platformId })
                        if (res.ok) {
                            promptInfo = res.data
                            promptMutated()
                            toastRequested("success", "已卸载人设区块")
                        } else if (res.error) {
                            toastRequested("error", res.error.message)
                        }
                    }
                }

                Item { Layout.fillWidth: true }

                IconButton {
                    iconName: "sparkle"
                    tooltip: "生成参考示例人设卡"
                    variant: "secondary"
                    onClicked: {
                        var res = Core.callCore("create_example_persona", {})
                        if (res.ok) {
                            toastRequested("success", "已生成示例: " + res.data.name)
                            refreshPersonas()
                        } else if (res.error) {
                            toastRequested("error", res.error.message)
                        }
                    }
                }

                IconButton {
                    iconName: "upload"
                    tooltip: "导入人设卡 (.json / .md)"
                    variant: "secondary"
                    onClicked: {
                        var f = Core.pickFile("导入人设卡 (.json / .md)", "人设文件 (*.json *.md);;所有文件 (*.*)")
                        if (f && f.length > 0) {
                            var res = Core.callCore("import_persona", { "source_path": f })
                            if (res.ok) {
                                toastRequested("success", "已导入人设卡: " + res.data.name)
                                refreshPersonas()
                            } else if (res.error) {
                                toastRequested("error", res.error.message)
                            }
                        }
                    }
                }

                SoftButton {
                    text: "新建人设"
                    iconName: "plus"
                    variant: "primary"
                    fontSize: 12
                    onClicked: openEditor(null)
                }
            }
        }

        // 3. Persona Cards List (Flat & Clean)
        GlassCard {
            Layout.fillWidth: true
            Layout.fillHeight: true
            cornerRadius: 14

            ListView {
                id: personaList
                anchors.fill: parent
                anchors.margins: 10
                spacing: 8
                clip: true
                model: root.personas
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: GlassCard {
                    width: personaList.width - 8
                    implicitHeight: pCardCol.implicitHeight + 22
                    cornerRadius: 12
                    property bool isActive: root.promptInfo.active_persona && root.promptInfo.active_persona.persona_id === modelData.id
                    selected: isActive
                    customFill: isActive ? Theme.accentSoft : Theme.glassSubtle
                    customBorder: isActive ? Theme.accent : (cardHover.hovered ? Theme.accentSecondary : "transparent")

                    HoverHandler {
                        id: cardHover
                    }

                    ColumnLayout {
                        id: pCardCol
                        anchors.fill: parent
                        anchors.margins: 11
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 7

                            Text {
                                text: modelData.name
                                font.pixelSize: 14
                                font.bold: true
                                color: Theme.textPrimary
                            }

                            Rectangle {
                                visible: modelData.is_example === true
                                radius: 999
                                color: Theme.warningSoft
                                implicitWidth: exLbl.implicitWidth + 10
                                implicitHeight: 19
                                Text {
                                    id: exLbl
                                    anchors.centerIn: parent
                                    text: "示例"
                                    font.pixelSize: 10
                                    color: Theme.warning
                                }
                            }

                            Rectangle {
                                visible: Boolean(modelData.role_name && modelData.role_name.length > 0)
                                radius: 999
                                color: Theme.accentSoft
                                implicitWidth: rnLbl.implicitWidth + 10
                                implicitHeight: 19
                                Text {
                                    id: rnLbl
                                    anchors.centerIn: parent
                                    text: "称呼: " + (modelData.role_name || "")
                                    font.pixelSize: 10
                                    font.weight: Font.Medium
                                    color: Theme.accent
                                }
                            }

                            Repeater {
                                model: (modelData.tags || []).slice(0, 3)
                                delegate: Rectangle {
                                    radius: 999
                                    color: Theme.glassBg
                                    border.width: 1
                                    border.color: Theme.hairline
                                    implicitWidth: tTxt.implicitWidth + 10
                                    implicitHeight: 19
                                    Text {
                                        id: tTxt
                                        anchors.centerIn: parent
                                        text: modelData
                                        font.pixelSize: 10
                                        color: Theme.textSecondary
                                    }
                                }
                            }

                            Item { Layout.fillWidth: true }

                            SoftButton {
                                text: isActive ? "调整位置" : "启用注入"
                                iconName: isActive ? "edit" : "check"
                                variant: isActive ? "success" : "primary"
                                fontSize: 11
                                horizontalPadding: 11
                                verticalPadding: 4
                                enabled: platformInfo.write_supported === true
                                onClicked: root.openPositionPicker(modelData)
                            }
                            IconButton {
                                iconName: "edit"
                                tooltip: "编辑人设卡"
                                variant: "secondary"
                                onClicked: root.openEditor(modelData)
                            }
                            IconButton {
                                iconName: "copy"
                                tooltip: "复制人设卡 (自动追加序号)"
                                variant: "secondary"
                                onClicked: {
                                    var res = Core.callCore("clone_persona", { "id": modelData.id })
                                    if (res.ok) {
                                        toastRequested("success", "已复制为: " + res.data.name)
                                        root.refreshPersonas()
                                    } else if (res.error) {
                                        toastRequested("error", res.error.message)
                                    }
                                }
                            }
                            IconButton {
                                iconName: "download"
                                tooltip: "导出人设卡 (.json / .md)"
                                variant: "secondary"
                                onClicked: {
                                    var dest = Core.saveFile("导出人设卡", "JSON 人设 (*.persona.json);;Markdown 人设 (*.persona.md)", modelData.name + ".persona.json")
                                    if (dest && dest.length > 0) {
                                        var fmt = dest.toLowerCase().endsWith(".md") ? "md" : "json"
                                        var res = Core.callCore("export_persona", { "id": modelData.id, "dest_path": dest, "format": fmt })
                                        if (res.ok) toastRequested("success", "已导出到: " + res.data.exported_path)
                                        else if (res.error) toastRequested("error", res.error.message)
                                    }
                                }
                            }
                            IconButton {
                                iconName: "trash"
                                tooltip: "删除人设卡"
                                variant: "danger"
                                onClicked: {
                                    var targetCard = modelData
                                    var wasActive = isActive
                                    if (wasActive) {
                                        root.openConfirm(
                                            "确认删除正在注入的人设卡",
                                            "人设卡「" + targetCard.name + "」当前正注入在 " + platformId + " 的系统提示词中。\n\n删除该人设卡将自动恢复并加载原版基线（baseline.md），卸载当前人设内容，且人设卡本身不可恢复。是否确定继续？",
                                            "确认删除并恢复基线",
                                            "danger",
                                            function() {
                                                var res = Core.callCore("delete_persona", { "id": targetCard.id })
                                                if (res.ok) {
                                                    var restoredList = (res.data && res.data.restored_platforms) ? res.data.restored_platforms : []
                                                    toastRequested("info", restoredList.length > 0
                                                        ? ("已删除人设卡「" + targetCard.name + "」，并已恢复原版基线")
                                                        : ("已删除人设卡: " + targetCard.name))
                                                    root.refreshAll()
                                                    root.promptMutated()
                                                } else if (res.error) {
                                                    toastRequested("error", res.error.message)
                                                }
                                            }
                                        )
                                    } else {
                                        root.openConfirm(
                                            "确认删除人设卡",
                                            "确定要删除人设卡「" + targetCard.name + "」吗？删除后无法恢复。",
                                            "确认删除",
                                            "danger",
                                            function() {
                                                var res = Core.callCore("delete_persona", { "id": targetCard.id })
                                                if (res.ok) {
                                                    toastRequested("info", "已删除人设卡: " + targetCard.name)
                                                    root.refreshPersonas()
                                                } else if (res.error) {
                                                    toastRequested("error", res.error.message)
                                                }
                                            }
                                        )
                                    }
                                }
                            }
                        }

                        Text {
                            text: modelData.summary
                            font.pixelSize: 12
                            color: Theme.textSecondary
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                        }
                    }
                }
            }
        }
    }

    // Modal 1: Backups & Restore Drawer
    FrostedModal {
        id: backupsModal
        parent: root.modalOverlayParent ? root.modalOverlayParent : root
        open: root.showBackupsModal
        blurSourceItem: root.blurSourceItem
        dismissOnBackdropClick: true
        modalWidth: 720
        modalHeight: 530
        cornerRadius: 16
        z: 50
        onDismissRequested: {
            root.showBackupsModal = false
            root.clearBackupSelection()
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: "系统提示词备份与恢复 (" + platformId + ")"
                    font.pixelSize: 15
                    font.bold: true
                    color: Theme.textPrimary
                }
                Item { Layout.fillWidth: true }
                IconButton {
                    iconName: "close"
                    tooltip: "关闭"
                    variant: "secondary"
                    onClicked: {
                        root.showBackupsModal = false
                        root.clearBackupSelection()
                    }
                }
            }

            // Batch management bar (for non-baseline snapshots)
            Rectangle {
                visible: root.snapshotIds().length > 0
                Layout.fillWidth: true
                implicitHeight: 38
                radius: 10
                color: Theme.glassSubtle
                border.width: 1
                border.color: Theme.hairline

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 10

                    SoftButton {
                        text: root.selectedBackupCount >= root.snapshotIds().length && root.snapshotIds().length > 0 ? "取消全选" : "全选快照"
                        variant: "secondary"
                        fontSize: 11
                        horizontalPadding: 10
                        verticalPadding: 3
                        onClicked: root.toggleSelectAllSnapshots()
                    }

                    Text {
                        text: "已选 " + root.selectedBackupCount + " / " + root.snapshotIds().length + " 份快照（原版基线永久受保护）"
                        font.pixelSize: 11
                        color: Theme.textSecondary
                        Layout.fillWidth: true
                    }

                    SoftButton {
                        text: "批量删除" + (root.selectedBackupCount > 0 ? (" (" + root.selectedBackupCount + ")") : "")
                        iconName: "trash"
                        variant: "danger"
                        fontSize: 11
                        horizontalPadding: 10
                        verticalPadding: 3
                        enabled: root.selectedBackupCount > 0
                        onClicked: {
                            var ids = root.selectedSnapshotIdList()
                            if (ids.length === 0) return
                            root.openConfirm(
                                "确认批量删除快照",
                                "即将永久删除已选中的 " + ids.length + " 份快照备份（原版基线不受影响），删除后无法恢复。是否继续？",
                                "确认批量删除",
                                "danger",
                                function() { root.executeDeleteBackups(ids) }
                            )
                        }
                    }
                }
            }

            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 8
                clip: true
                model: root.backups
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Rectangle {
                    width: ListView.view.width - 6
                    height: 58
                    radius: 10
                    property bool isBaseline: modelData.kind === "baseline"
                    property bool isChecked: !isBaseline && root.isBackupSelected(modelData.id)
                    color: isBaseline ? Theme.successSoft : (isChecked ? Theme.accentSoft : Theme.glassSubtle)
                    border.width: 1
                    border.color: isBaseline ? Theme.success : (isChecked ? Theme.accent : Theme.hairline)

                    RowLayout {
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 10

                        // Snapshot checkbox OR baseline protected badge
                        Rectangle {
                            visible: !isBaseline
                            width: 18
                            height: 18
                            radius: 5
                            color: isChecked ? Theme.accent : Theme.inputBg
                            border.width: 1.5
                            border.color: isChecked ? Theme.accent : Theme.inputBorder
                            Behavior on color { ColorAnimation { duration: 120 } }
                            Behavior on border.color { ColorAnimation { duration: 120 } }

                            IconGlyph {
                                visible: isChecked
                                anchors.centerIn: parent
                                name: "check"
                                size: 11
                                color: "#FFFFFF"
                            }

                            MouseArea {
                                anchors.fill: parent
                                anchors.margins: -6
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.toggleBackupSelected(modelData.id)
                            }
                        }

                        Rectangle {
                            visible: isBaseline
                            radius: 6
                            color: Theme.successSoft
                            border.width: 1
                            border.color: Theme.success
                            implicitWidth: protLbl.implicitWidth + 10
                            implicitHeight: 20
                            Text {
                                id: protLbl
                                anchors.centerIn: parent
                                text: "受保护"
                                font.pixelSize: 10
                                font.weight: Font.DemiBold
                                color: Theme.success
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            Text {
                                text: (isBaseline ? "[原版基线] " : "[快照] ") + modelData.reason
                                font.pixelSize: 13
                                font.weight: Font.DemiBold
                                color: Theme.textPrimary
                            }
                            Text {
                                text: modelData.filename + " · " + modelData.size_bytes + " bytes · " + modelData.created_at
                                font.pixelSize: 11
                                color: Theme.textSecondary
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                        }
                        IconButton {
                            iconName: "folder"
                            tooltip: "打开备份文件位置"
                            variant: "ghost"
                            onClicked: Core.openInExplorer(modelData.path)
                        }
                        SoftButton {
                            text: "恢复"
                            variant: isBaseline ? "success" : "primary"
                            fontSize: 11
                            enabled: platformInfo.write_supported === true
                            onClicked: {
                                var res = Core.callCore("restore_prompt_backup", {
                                    "platform": platformId,
                                    "backup_id": modelData.id
                                })
                                if (res.ok) {
                                    root.promptInfo = res.data
                                    root.showBackupsModal = false
                                    root.clearBackupSelection()
                                    root.promptMutated()
                                    toastRequested("success", "已恢复系统提示词至: " + modelData.filename)
                                } else if (res.error) {
                                    toastRequested("error", res.error.message)
                                }
                            }
                        }
                        IconButton {
                            visible: !isBaseline
                            iconName: "trash"
                            tooltip: "删除此快照"
                            variant: "danger"
                            buttonSize: 28
                            onClicked: {
                                var target = modelData
                                root.openConfirm(
                                    "确认删除快照",
                                    "确定要永久删除快照「" + target.filename + "」吗？删除后无法恢复。",
                                    "确认删除",
                                    "danger",
                                    function() { root.executeDeleteBackups([target.id]) }
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    // Modal 2: Live Prompt File Preview
    FrostedModal {
        id: previewModal
        parent: root.modalOverlayParent ? root.modalOverlayParent : root
        open: root.showPromptPreviewModal
        blurSourceItem: root.blurSourceItem
        dismissOnBackdropClick: true
        modalWidth: 780
        modalHeight: 560
        cornerRadius: 16
        z: 50
        onDismissRequested: root.showPromptPreviewModal = false

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: root.promptInfo.prompt_path || ""
                    font.pixelSize: 13
                    font.bold: true
                    color: Theme.textPrimary
                    elide: Text.ElideMiddle
                    Layout.fillWidth: true
                }
                IconButton {
                    iconName: "close"
                    tooltip: "关闭"
                    variant: "secondary"
                    onClicked: root.showPromptPreviewModal = false
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 11
                color: Theme.inputBg
                border.width: 1
                border.color: Theme.hairline
                ScrollView {
                    anchors.fill: parent
                    anchors.margins: 6
                    TextArea {
                        readOnly: true
                        selectByMouse: true
                        wrapMode: TextEdit.Wrap
                        text: root.promptInfo.preview_content || "(文件尚不存在或为空)"
                        font.family: "Cascadia Mono"
                        font.pixelSize: 12
                        color: Theme.textPrimary
                        background: null
                    }
                }
            }
        }
    }

    // Modal 3: Persona Card Editor + Live Markdown Preview
    FrostedModal {
        id: editorModal
        parent: root.modalOverlayParent ? root.modalOverlayParent : root
        open: root.showEditorModal
        blurSourceItem: root.blurSourceItem
        dismissOnBackdropClick: false
        modalWidth: 920
        modalHeight: 640
        cornerRadius: 16
        z: 60

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 12

                RowLayout {
                    Layout.fillWidth: true
                    Text {
                        text: root.editId.length > 0 ? "编辑人设卡" : "新建人设卡"
                        font.pixelSize: 16
                        font.bold: true
                        color: Theme.textPrimary
                    }
                    Text {
                        text: "名称与简介仅用于管理展示（不注入提示词）；下方选填项将注入系统提示词"
                        font.pixelSize: 12
                        color: Theme.textSecondary
                    }
                    Item { Layout.fillWidth: true }
                    SoftButton {
                        text: "取消"
                        variant: "secondary"
                        onClicked: root.showEditorModal = false
                    }
                    SoftButton {
                        text: {
                            var isEditingActive = root.editId.length > 0 && root.promptInfo.active_persona && root.promptInfo.active_persona.persona_id === root.editId && platformInfo.write_supported === true && root.positionOverlay !== null
                            return isEditingActive ? "下一步：对比并重注入" : "保存"
                        }
                        iconName: "check"
                        variant: "primary"
                        onClicked: {
                            var isEditingActive = root.editId.length > 0 && root.promptInfo.active_persona && root.promptInfo.active_persona.persona_id === root.editId && platformInfo.write_supported === true && root.positionOverlay !== null
                            if (isEditingActive) {
                                var opened = root.positionOverlay.openDiffForEditedPersona(
                                    root.buildDraft(),
                                    root.promptInfo.active_persona.anchor || "top",
                                    root.promptInfo.active_persona.mode || "anchor",
                                    root.promptInfo
                                )
                                if (opened) {
                                    root.showEditorModal = false
                                }
                                return
                            }
                            var res = Core.callCore("upsert_persona", { "draft": root.buildDraft() })
                            if (res.ok) {
                                root.showEditorModal = false
                                toastRequested("success", "已保存人设卡: " + res.data.name)
                                root.refreshPersonas()
                            } else if (res.error) {
                                toastRequested("error", res.error.message)
                            }
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 14

                    ScrollView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        contentWidth: availableWidth

                        ColumnLayout {
                            width: parent.width - 12
                            spacing: 9

                            Text { text: "人设卡名称 *（必填，仅用于管理，不注入）"; font.pixelSize: 12; font.weight: Font.DemiBold; color: Theme.textPrimary }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 34; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextField {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editName
                                    placeholderText: "例如：冷静架构师"
                                    placeholderTextColor: Theme.textMuted
                                    color: Theme.textPrimary; background: null
                                    onTextChanged: root.editName = text
                                }
                            }

                            Text { text: "人设卡简介 *（必填，仅用于管理，不注入）"; font.pixelSize: 12; font.weight: Font.DemiBold; color: Theme.textPrimary }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 58; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextArea {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editSummary
                                    placeholderText: "一句话概括定位与适用场景..."
                                    placeholderTextColor: Theme.textMuted
                                    wrapMode: TextEdit.Wrap; color: Theme.textPrimary; background: null
                                    onTextChanged: root.editSummary = text
                                }
                            }

                            Text { text: "名字 / 称呼（选填，注入提示词）"; font.pixelSize: 12; font.weight: Font.Medium; color: Theme.accent }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 34; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextField {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editRoleName
                                    placeholderText: "例如：诺亚、墨衡、小智（让模型知道你这样叫它）"
                                    placeholderTextColor: Theme.textMuted
                                    color: Theme.textPrimary; background: null
                                    onTextChanged: { root.editRoleName = text; root.updateLivePreview() }
                                }
                            }

                            Text { text: "基本人设（选填）"; font.pixelSize: 12; color: Theme.textSecondary }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 70; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextArea {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editBasePersona
                                    placeholderText: "身份背景、视角定位与性格特征..."
                                    placeholderTextColor: Theme.textMuted
                                    wrapMode: TextEdit.Wrap; color: Theme.textPrimary; background: null
                                    onTextChanged: { root.editBasePersona = text; root.updateLivePreview() }
                                }
                            }

                            Text { text: "回复规则（选填）"; font.pixelSize: 12; color: Theme.textSecondary }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 74; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextArea {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editReplyRules
                                    placeholderText: "先给结论再给步骤、验证原则等..."
                                    placeholderTextColor: Theme.textMuted
                                    wrapMode: TextEdit.Wrap; color: Theme.textPrimary; background: null
                                    onTextChanged: { root.editReplyRules = text; root.updateLivePreview() }
                                }
                            }

                            Text { text: "语气与风格（选填）"; font.pixelSize: 12; color: Theme.textSecondary }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 52; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextArea {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editToneStyle
                                    placeholderText: "简练、克制、结构化..."
                                    placeholderTextColor: Theme.textMuted
                                    wrapMode: TextEdit.Wrap; color: Theme.textPrimary; background: null
                                    onTextChanged: { root.editToneStyle = text; root.updateLivePreview() }
                                }
                            }

                            Text { text: "边界与禁忌（选填）"; font.pixelSize: 12; color: Theme.textSecondary }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 58; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextArea {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editConstraints
                                    placeholderText: "禁止编造、禁止事项..."
                                    placeholderTextColor: Theme.textMuted
                                    wrapMode: TextEdit.Wrap; color: Theme.textPrimary; background: null
                                    onTextChanged: { root.editConstraints = text; root.updateLivePreview() }
                                }
                            }

                            Text { text: "标签（选填，逗号分隔）"; font.pixelSize: 12; color: Theme.textSecondary }
                            Rectangle {
                                Layout.fillWidth: true; implicitHeight: 34; radius: 9; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                TextField {
                                    anchors.fill: parent; anchors.margins: 4
                                    text: root.editTags
                                    placeholderText: "工程, 架构"
                                    placeholderTextColor: Theme.textMuted
                                    color: Theme.textPrimary; background: null
                                    onTextChanged: root.editTags = text
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "自定义扩展段落（选填）"; font.pixelSize: 12; color: Theme.textSecondary }
                                Item { Layout.fillWidth: true }
                                SoftButton {
                                    text: "+ 添加段落"
                                    variant: "ghost"
                                    fontSize: 11
                                    onClicked: {
                                        var copy = root.editExtraSections.slice()
                                        copy.push({ "title": "", "content": "" })
                                        root.editExtraSections = copy
                                    }
                                }
                            }

                            Repeater {
                                model: root.editExtraSections
                                delegate: Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: exCol.implicitHeight + 14
                                    radius: 9
                                    color: Theme.glassSubtle
                                    border.width: 1
                                    border.color: Theme.hairline
                                    ColumnLayout {
                                        id: exCol
                                        anchors.fill: parent
                                        anchors.margins: 7
                                        spacing: 6
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Rectangle {
                                                Layout.fillWidth: true; implicitHeight: 30; radius: 8; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                                TextField {
                                                    anchors.fill: parent; anchors.margins: 3
                                                    text: modelData.title
                                                    placeholderText: "段落标题"
                                                    color: Theme.textPrimary; background: null
                                                    onTextChanged: { root.editExtraSections[index].title = text; root.updateLivePreview() }
                                                }
                                            }
                                            IconButton {
                                                iconName: "trash"
                                                tooltip: "移除此扩展段"
                                                variant: "danger"
                                                buttonSize: 28
                                                onClicked: {
                                                    var copy = root.editExtraSections.slice()
                                                    copy.splice(index, 1)
                                                    root.editExtraSections = copy
                                                    root.updateLivePreview()
                                                }
                                            }
                                        }
                                        Rectangle {
                                            Layout.fillWidth: true; implicitHeight: 50; radius: 8; color: Theme.inputBg; border.width: 1; border.color: Theme.inputBorder
                                            TextArea {
                                                anchors.fill: parent; anchors.margins: 3
                                                text: modelData.content
                                                placeholderText: "段落内容..."
                                                wrapMode: TextEdit.Wrap; color: Theme.textPrimary; background: null
                                                onTextChanged: { root.editExtraSections[index].content = text; root.updateLivePreview() }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    GlassCard {
                        Layout.preferredWidth: 320
                        Layout.fillHeight: true
                        cornerRadius: 11
                        customFill: Theme.glassSubtle
                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 8
                            Text {
                                text: "注入内容实时预览"
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                                color: Theme.textSecondary
                            }
                            ScrollView {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                TextArea {
                                    readOnly: true
                                    wrapMode: TextEdit.Wrap
                                    text: root.livePreviewMd.trim().length > 0 ? root.livePreviewMd : "（当前未填写可注入字段；名称与简介仅用于管理，不会注入到系统提示词）"
                                    font.family: "Cascadia Mono"
                                    font.pixelSize: 12
                                    color: Theme.textPrimary
                                    background: null
                                }
                            }
                        }
                    }
                }
        }
    }

    // Modal 4: Secondary Confirmation Modal (Persona Deletion / Snapshot Deletion)
    FrostedModal {
        id: confirmModal
        parent: root.modalOverlayParent ? root.modalOverlayParent : root
        open: root.showConfirmModal
        blurSourceItem: root.blurSourceItem
        dismissOnBackdropClick: false
        modalWidth: 480
        modalHeight: confirmCol.implicitHeight + 44
        cornerRadius: 16
        z: 80

        ColumnLayout {
            id: confirmCol
            anchors.fill: parent
            anchors.margins: 22
            spacing: 14

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Rectangle {
                    width: 32; height: 32; radius: 10
                    color: root.confirmVariant === "danger" ? Theme.dangerSoft : Theme.warningSoft
                    IconGlyph {
                        anchors.centerIn: parent
                        name: "warning"
                        size: 16
                        color: root.confirmVariant === "danger" ? Theme.danger : Theme.warning
                    }
                }
                Text {
                    text: root.confirmTitle
                    font.pixelSize: 15
                    font.bold: true
                    color: Theme.textPrimary
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                }
            }

            Text {
                text: root.confirmMessage
                font.pixelSize: 13
                color: Theme.textSecondary
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Item { Layout.fillWidth: true }
                SoftButton {
                    text: "取消"
                    variant: "secondary"
                    onClicked: root.closeConfirm()
                }
                SoftButton {
                    text: root.confirmButtonText
                    variant: root.confirmVariant
                    onClicked: {
                        var fn = root.pendingConfirmAction
                        root.closeConfirm()
                        if (fn) fn()
                    }
                }
            }
        }
    }
}
