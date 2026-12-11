import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import AgentManage

Item {
    id: root
    property string platformId: "antigravity"
    property var platformInfo: ({})
    property var allPlatforms: []
    property var conflictDialog: null
    signal toastRequested(string kind, string text)
    signal skillsMutated()

    property var allSkills: []
    property var filteredSkills: []
    property var skillByKey: ({})
    property var selectedSkill: null
    property var selectedDetail: null

    property string movingSkillKey: ""
    property int movingDirection: 1 // +1 downward (disable -> bottom), -1 upward (enable -> top)
    property var pendingToggle: null

    property string searchQuery: ""
    property string filterMode: "all" // all | enabled | disabled
    property bool includeOtherPlatforms: false
    property bool includeReadonly: true
    property bool showExtraFilters: false

    ListModel {
        id: skillListModel
    }

    Timer {
        id: toggleStageTimer
        interval: 420
        repeat: false
        onTriggered: {
            if (!root.pendingToggle) return
            var req = root.pendingToggle
            root.pendingToggle = null
            root.movingSkillKey = req.key
            root.movingDirection = req.nextVal ? -1 : 1
            if (req.skill.is_companion) {
                root.toggleCompanion(root.platformId, req.nextVal, req.key, req.skill.name)
            } else {
                root.toggleOwnSkill(req.skill, req.nextVal, false, "ask", req.key)
            }
        }
    }

    Timer {
        id: moveHighlightTimer
        interval: 680
        repeat: false
        onTriggered: root.movingSkillKey = ""
    }

    function skillKeyOf(s) {
        if (!s) return ""
        if (s.is_companion) return "companion:" + (s.name || "")
        return (s.source_platform || "") + ":" + (s.scope || "") + ":" + (s.name || "")
    }

    function makeModelRow(s) {
        return {
            "skillKey": skillKeyOf(s),
            "skillId": s.id || "",
            "name": s.name || "",
            "description": s.description || "",
            "source_label": s.source_label || "",
            "scope": s.scope || "",
            "enabled": !!s.enabled,
            "readonly": !!s.readonly,
            "is_companion": !!s.is_companion,
            "token_count": Number(s.token_count || 0),
            "is_restricted": !!(s.restriction && s.restriction.is_restricted_for_current)
        }
    }

    function findModelIndexByKey(k) {
        for (var i = 0; i < skillListModel.count; i++) {
            if (skillListModel.get(i).skillKey === k) return i
        }
        return -1
    }

    function revertToggleSwitch(key, originalVal) {
        var idx = findModelIndexByKey(key)
        if (idx >= 0) {
            skillListModel.setProperty(idx, "enabled", originalVal)
        }
        root.movingSkillKey = ""
    }

    function requestAnimatedToggle(skillObj, nextVal) {
        if (!skillObj) return
        var key = skillKeyOf(skillObj)
        // If another toggle timer is pending, flush/ignore overlap safely
        if (toggleStageTimer.running) {
            toggleStageTimer.stop()
            if (root.pendingToggle) {
                revertToggleSwitch(root.pendingToggle.key, !root.pendingToggle.nextVal)
                root.pendingToggle = null
            }
        }
        // Stage 1 (0..290ms): slide the switch smoothly in place first
        var idx = findModelIndexByKey(key)
        if (idx >= 0) {
            skillListModel.setProperty(idx, "enabled", nextVal)
        }
        root.pendingToggle = { key: key, skill: skillObj, nextVal: nextVal }
        toggleStageTimer.restart()
    }

    function syncSkillModel(nextList, animateMoves) {
        var lookup = ({})
        for (var j = 0; j < nextList.length; j++) {
            lookup[skillKeyOf(nextList[j])] = nextList[j]
        }
        skillByKey = lookup

        if (!animateMoves || skillListModel.count === 0) {
            skillListModel.clear()
            for (var k = 0; k < nextList.length; k++) {
                skillListModel.append(makeModelRow(nextList[k]))
            }
            return
        }

        // Remove items no longer in filtered list (triggers remove/removeDisplaced transition)
        for (var r = skillListModel.count - 1; r >= 0; r--) {
            var rk = skillListModel.get(r).skillKey
            if (!lookup[rk]) {
                skillListModel.remove(r, 1)
            }
        }

        // Move the toggled skill directly in ONE atomic move() FIRST so Qt ListView plays
        // `move: Transition` (smooth glide with scale lift & z:50) on that exact card,
        // while all intermediate rows smoothly part via `moveDisplaced`.
        if (root.movingSkillKey && root.movingSkillKey.length > 0) {
            var targetPos = -1
            for (var t = 0; t < nextList.length; t++) {
                if (skillKeyOf(nextList[t]) === root.movingSkillKey) {
                    targetPos = t
                    break
                }
            }
            var curPos = findModelIndexByKey(root.movingSkillKey)
            if (targetPos >= 0 && curPos >= 0 && curPos !== targetPos) {
                skillListModel.move(curPos, Math.min(targetPos, skillListModel.count - 1), 1)
            }
        }

        // Update surviving rows in place and reconcile any remaining positions
        for (var i = 0; i < nextList.length; i++) {
            var item = nextList[i]
            var key = skillKeyOf(item)
            var row = makeModelRow(item)
            var curIdx = findModelIndexByKey(key)
            if (curIdx === -1) {
                skillListModel.insert(i, row)
            } else {
                skillListModel.setProperty(curIdx, "skillId", row.skillId)
                skillListModel.setProperty(curIdx, "name", row.name)
                skillListModel.setProperty(curIdx, "description", row.description)
                skillListModel.setProperty(curIdx, "source_label", row.source_label)
                skillListModel.setProperty(curIdx, "scope", row.scope)
                skillListModel.setProperty(curIdx, "enabled", row.enabled)
                skillListModel.setProperty(curIdx, "readonly", row.readonly)
                skillListModel.setProperty(curIdx, "is_companion", row.is_companion)
                skillListModel.setProperty(curIdx, "token_count", row.token_count)
                skillListModel.setProperty(curIdx, "is_restricted", row.is_restricted)
                if (curIdx !== i) {
                    skillListModel.move(curIdx, i, 1)
                }
            }
        }
    }

    function formatTokens(n) {
        var v = Number(n || 0)
        if (v >= 1000) return (v / 1000).toFixed(1) + "k tok"
        return v + " tok"
    }

    function refreshSkills(animateMoves) {
        var res = Core.callCore("list_skills", {
            "platform": platformId,
            "include_other": includeOtherPlatforms,
            "include_readonly": includeReadonly
        })
        if (res.ok) {
            allSkills = res.data || []
            applyFilter(!!animateMoves)
            if (selectedSkill) {
                var found = null
                for (var i = 0; i < allSkills.length; i++) {
                    if (allSkills[i].name === selectedSkill.name && allSkills[i].source_platform === selectedSkill.source_platform) {
                        found = allSkills[i]
                        break
                    }
                }
                if (found) selectSkill(found)
                else if (filteredSkills.length > 0) selectSkill(filteredSkills[0])
                else { selectedSkill = null; selectedDetail = null }
            } else if (filteredSkills.length > 0) {
                selectSkill(filteredSkills[0])
            }
        } else if (res.error) {
            toastRequested("error", res.error.message || "加载 Skill 列表失败")
        }
    }

    function applyFilter(animateMoves) {
        var q = searchQuery.trim().toLowerCase()
        var out = []
        for (var i = 0; i < allSkills.length; i++) {
            var s = allSkills[i]
            if (filterMode === "enabled" && !s.enabled) continue
            if (filterMode === "disabled" && s.enabled) continue
            if (q.length > 0) {
                var hay = (s.name + " " + s.description + " " + s.source_label).toLowerCase()
                if (hay.indexOf(q) === -1) continue
            }
            out.push(s)
        }
        filteredSkills = out
        syncSkillModel(out, !!animateMoves)
    }

    function selectSkill(skill) {
        var prevId = selectedSkill ? selectedSkill.id : ""
        selectedSkill = skill
        var res = Core.callCore("get_skill_detail", {
            "path": skill.path,
            "platform": platformId,
            "source_platform": skill.source_platform,
            "theme": Core.currentTheme
        })
        if (res.ok) {
            selectedDetail = res.data
            if (prevId !== skill.id) detailEnterAnim.restart()
        } else {
            selectedDetail = null
            if (res.error) toastRequested("error", res.error.message)
        }
    }

    ParallelAnimation {
        id: detailEnterAnim
        NumberAnimation { target: detailContentCol; property: "opacity"; from: 0.3; to: 1.0; duration: 180; easing.type: Easing.OutCubic }
        NumberAnimation { target: detailTranslate; property: "y"; from: 8; to: 0; duration: 180; easing.type: Easing.OutCubic }
    }

    function toggleOwnSkill(skill, nextEnable, forceRestricted, conflictPolicy, animKey) {
        var res = Core.callCore("set_skill_enabled", {
            "platform": platformId,
            "skill_name": skill.name,
            "enable": nextEnable,
            "force_restricted": !!forceRestricted,
            "conflict_policy": conflictPolicy || "ask"
        })
        if (res.ok) {
            toastRequested("success", nextEnable ? ("已启用: " + skill.name) : ("已移入收容库: " + skill.name))
            skillsMutated()
            refreshSkills(true)
            moveHighlightTimer.restart()
        } else if (res.error) {
            if (animKey) revertToggleSwitch(animKey, !nextEnable)
            if (res.error.code === "PLATFORM_RESTRICTION_WARNING" && conflictDialog) {
                var matches = (res.error.details && res.error.details.restriction && res.error.details.restriction.matches) ? res.error.details.restriction.matches : []
                conflictDialog.openRestriction(
                    "检测到平台专属限制",
                    res.error.message + "\n继续启用可能无法在当前平台正常触发。",
                    matches,
                    function() {
                        root.movingSkillKey = skillKeyOf(skill)
                        root.movingDirection = nextEnable ? -1 : 1
                        toggleOwnSkill(skill, nextEnable, true, conflictPolicy, skillKeyOf(skill))
                    }
                )
            } else if (res.error.code === "NAME_CONFLICT" && conflictDialog) {
                var suggested = (res.error.details && res.error.details.suggested_rename) ? res.error.details.suggested_rename : ""
                conflictDialog.openConflict(
                    "存在同名 Skill 冲突",
                    res.error.message,
                    suggested,
                    function(policy) {
                        root.movingSkillKey = skillKeyOf(skill)
                        root.movingDirection = nextEnable ? -1 : 1
                        toggleOwnSkill(skill, nextEnable, forceRestricted, policy, skillKeyOf(skill))
                    }
                )
            } else {
                toastRequested("error", res.error.message)
            }
        }
    }

    function enableExternal(skill, forceRestricted, conflictPolicy) {
        var res = Core.callCore("enable_external_skill", {
            "platform": platformId,
            "source_platform": skill.source_platform,
            "source_path": skill.path,
            "force_restricted": !!forceRestricted,
            "conflict_policy": conflictPolicy || "ask"
        })
        if (res.ok) {
            toastRequested("success", "已跨平台复制启用: " + skill.name)
            skillsMutated()
            refreshSkills()
        } else if (res.error) {
            if (res.error.code === "PLATFORM_RESTRICTION_WARNING" && conflictDialog) {
                var matches = (res.error.details && res.error.details.restriction && res.error.details.restriction.matches) ? res.error.details.restriction.matches : []
                conflictDialog.openRestriction(
                    "跨平台启用限制提示",
                    res.error.message + "\n该 Skill 包含其他平台专属特征，是否仍然复制并启用？",
                    matches,
                    function() { enableExternal(skill, true, conflictPolicy) }
                )
            } else if (res.error.code === "NAME_CONFLICT" && conflictDialog) {
                var suggested = (res.error.details && res.error.details.suggested_rename) ? res.error.details.suggested_rename : ""
                conflictDialog.openConflict(
                    "目标平台存在同名 Skill",
                    res.error.message,
                    suggested,
                    function(policy) { enableExternal(skill, true, policy) }
                )
            } else {
                toastRequested("error", res.error.message)
            }
        }
    }

    function handleImportPath(srcPath, conflictPolicy) {
        if (!srcPath || srcPath.length === 0) return
        var res = Core.callCore("import_skill", {
            "platform": platformId,
            "source_path": srcPath,
            "conflict_policy": conflictPolicy || "ask"
        })
        if (res.ok) {
            var d = res.data
            if (d.restriction && d.restriction.is_restricted_for_current) {
                toastRequested("warning", "已导入「" + d.skill_name + "」：" + d.restriction.warning_summary)
            } else {
                toastRequested("success", "成功导入 Skill: " + d.skill_name)
            }
            skillsMutated()
            refreshSkills()
        } else if (res.error) {
            if (res.error.code === "NAME_CONFLICT" && conflictDialog) {
                var suggested = (res.error.details && res.error.details.suggested_rename) ? res.error.details.suggested_rename : ""
                conflictDialog.openConflict(
                    "导入命名冲突",
                    res.error.message,
                    suggested,
                    function(policy) { handleImportPath(srcPath, policy) }
                )
            } else {
                toastRequested("error", res.error.message)
            }
        }
    }

    function toggleCompanion(targetPid, enable, animKey, skillName) {
        var sName = skillName || "agent-manage-cli"
        var res = Core.callCore("toggle_companion_skill", {
            "platform": targetPid,
            "skill_name": sName,
            "enable": enable
        })
        if (res.ok) {
            toastRequested("success", (enable ? "已在 " : "已从 ") + targetPid + (enable ? (" 启用 " + sName) : (" 移除 " + sName)))
            skillsMutated()
            refreshSkills(true)
            moveHighlightTimer.restart()
        } else if (res.error) {
            if (animKey) revertToggleSwitch(animKey, !enable)
            toastRequested("error", res.error.message)
        }
    }

    onPlatformIdChanged: {
        toggleStageTimer.stop()
        root.pendingToggle = null
        root.movingSkillKey = ""
        refreshSkills(false)
    }
    Connections {
        target: Core
        function onCurrentThemeChanged() {
            if (root.selectedSkill) root.selectSkill(root.selectedSkill)
        }
    }
    Component.onCompleted: refreshSkills()

    ColumnLayout {
        anchors.fill: parent
        spacing: 10

        // Compact Readonly Notice (only on Codex/dsh)
        Rectangle {
            visible: platformInfo && platformInfo.write_supported === false
            Layout.fillWidth: true
            implicitHeight: 32
            radius: 10
            color: Theme.warningSoft
            border.width: 1
            border.color: Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.35)
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 8
                IconGlyph { name: "warning"; size: 14; color: Theme.warning }
                Text {
                    text: platformInfo.status_note || "当前平台仅开放只读预览与配套交互 Skill。"
                    font.pixelSize: 11
                    color: Theme.textPrimary
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
            }
        }

        // Sleek Single-Row Flat Toolbar + Collapsible Extra Filters
        GlassCard {
            Layout.fillWidth: true
            implicitHeight: tbWrap.implicitHeight + 16
            cornerRadius: Theme.liquidGlass ? 16 : 13
            liveRefract: true
            clip: true
            Behavior on implicitHeight { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

            ColumnLayout {
                id: tbWrap
                anchors.fill: parent
                anchors.margins: 8
                spacing: 8

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    // Search bar with search icon
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 32
                        radius: 9
                        color: Theme.inputBg
                        border.width: 1
                        border.color: Theme.inputBorder
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 9
                            anchors.rightMargin: 6
                            spacing: 6
                            IconGlyph { name: "search"; size: 14; color: Theme.textMuted }
                            TextField {
                                Layout.fillWidth: true
                                placeholderText: "搜索 Skill..."
                                placeholderTextColor: Theme.textMuted
                                color: Theme.textPrimary
                                font.pixelSize: 12
                                background: null
                                onTextChanged: {
                                    root.searchQuery = text
                                    root.applyFilter()
                                }
                            }
                        }
                    }

                    // Segmented filter tabs
                    SegmentedControl {
                        currentId: root.filterMode
                        itemHeight: 26
                        itemPadding: 10
                        items: [
                            { id: "all", label: "全部" },
                            { id: "enabled", label: "启用" },
                            { id: "disabled", label: "停用" }
                        ]
                        onSelected: function(id) {
                            root.filterMode = id
                            root.applyFilter()
                        }
                    }

                    // Cross-platform toggle pill
                    SoftButton {
                        text: "非本平台"
                        iconName: root.includeOtherPlatforms ? "check" : "plus"
                        variant: root.includeOtherPlatforms ? "primary" : "secondary"
                        fontSize: 11
                        horizontalPadding: 10
                        verticalPadding: 4
                        onClicked: {
                            root.includeOtherPlatforms = !root.includeOtherPlatforms
                            root.refreshSkills()
                        }
                    }

                    IconButton {
                        iconName: "zip"
                        tooltip: "导入 Skill 压缩包 (.zip) 或 SKILL.md"
                        variant: "secondary"
                        enabled: platformInfo.write_supported === true
                        onClicked: {
                            var p = Core.pickFile("选择 Skill 压缩包 (.zip) 或 SKILL.md", "Skill 包 (*.zip *.md);;所有文件 (*.*)")
                            root.handleImportPath(p, "ask")
                        }
                    }

                    IconButton {
                        iconName: "folder"
                        tooltip: "导入 Skill 文件夹"
                        variant: "secondary"
                        enabled: platformInfo.write_supported === true
                        onClicked: {
                            var d = Core.pickFolder("选择包含 SKILL.md 的文件夹")
                            root.handleImportPath(d, "ask")
                        }
                    }

                    IconButton {
                        iconName: "filter"
                        tooltip: "展开/收起额外筛选选项"
                        variant: root.showExtraFilters ? "primary" : "ghost"
                        onClicked: root.showExtraFilters = !root.showExtraFilters
                    }

                    IconButton {
                        iconName: "refresh"
                        tooltip: "刷新 Skill 列表"
                        variant: "ghost"
                        onClicked: root.refreshSkills()
                    }
                }

                // Collapsible extra filters
                Item {
                    Layout.fillWidth: true
                    implicitHeight: root.showExtraFilters ? extraFilterRow.implicitHeight : 0
                    opacity: root.showExtraFilters ? 1.0 : 0.0
                    visible: implicitHeight > 0.5
                    clip: true

                    Behavior on implicitHeight { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                    Behavior on opacity { NumberAnimation { duration: 150 } }

                    RowLayout {
                        id: extraFilterRow
                        width: parent.width
                        spacing: 12
                        Text {
                            text: "显示来源范围："
                            font.pixelSize: 11
                            color: Theme.textMuted
                        }
                        RowLayout {
                            spacing: 6
                            Text { text: "含插件与内置只读 Skill"; font.pixelSize: 11; color: Theme.textSecondary }
                            SoftSwitch {
                                checked: root.includeReadonly
                                onToggled: function(v) {
                                    root.includeReadonly = v
                                    root.refreshSkills()
                                }
                            }
                        }
                        Item { Layout.fillWidth: true }
                        Text {
                            text: "共 " + root.filteredSkills.length + " 项"
                            font.pixelSize: 11
                            color: Theme.textMuted
                        }
                    }
                }
            }
        }

        // Split Pane: Skill List + Detail
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 12

            GlassCard {
                Layout.preferredWidth: 330
                Layout.minimumWidth: 280
                Layout.fillHeight: true
                cornerRadius: Theme.liquidGlass ? 18 : 14
                liveRefract: true

                ListView {
                    id: skillListView
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 7
                    clip: true
                    model: skillListModel
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    // Smooth choreographed list transitions: toggled card glides to bottom/top while neighbors part smoothly!
                    move: Transition {
                        ParallelAnimation {
                            NumberAnimation { property: "y"; duration: 480; easing.type: Easing.InOutCubic }
                            SequentialAnimation {
                                NumberAnimation { property: "scale"; to: 1.028; duration: 150; easing.type: Easing.OutCubic }
                                NumberAnimation { property: "scale"; to: 1.0; duration: 330; easing.type: Easing.OutCubic }
                            }
                        }
                    }
                    moveDisplaced: Transition {
                        NumberAnimation { property: "y"; duration: 400; easing.type: Easing.OutCubic }
                    }
                    remove: Transition {
                        ParallelAnimation {
                            NumberAnimation { property: "opacity"; to: 0.0; duration: 290; easing.type: Easing.OutCubic }
                            NumberAnimation {
                                property: "y"
                                to: (ViewTransition.item ? ViewTransition.item.y : 0) + root.movingDirection * 52
                                duration: 310
                                easing.type: Easing.InCubic
                            }
                        }
                    }
                    removeDisplaced: Transition {
                        NumberAnimation { property: "y"; duration: 340; easing.type: Easing.OutCubic }
                    }
                    add: Transition {
                        NumberAnimation { property: "opacity"; from: 0.0; to: 1.0; duration: 220; easing.type: Easing.OutCubic }
                    }

                    delegate: Rectangle {
                        id: skillRowDelegate
                        width: skillListView.width - 6
                        height: rowCol.implicitHeight + 18
                        radius: 11
                        property bool isSelected: root.selectedSkill && root.skillKeyOf(root.selectedSkill) === model.skillKey
                        property bool isMoving: root.movingSkillKey === model.skillKey
                        z: isMoving ? 50 : 1
                        color: (isSelected || isMoving) ? Theme.accentSoft : (rowMouse.containsMouse ? Theme.glassElevated : Theme.glassSubtle)
                        border.width: (isSelected || isMoving) ? 1.5 : 1
                        border.color: (isSelected || isMoving) ? Theme.accent : Theme.hairline
                        scale: rowMouse.pressed ? 0.985 : 1.0
                        Behavior on color { ColorAnimation { duration: 140 } }
                        Behavior on border.color { ColorAnimation { duration: 160 } }
                        Behavior on scale { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }

                        // Animated left active bar
                        Rectangle {
                            width: 3
                            radius: 2
                            anchors.left: parent.left
                            anchors.leftMargin: 3
                            anchors.verticalCenter: parent.verticalCenter
                            height: (skillRowDelegate.isSelected || skillRowDelegate.isMoving) ? 22 : 0
                            opacity: (skillRowDelegate.isSelected || skillRowDelegate.isMoving) ? 1.0 : 0.0
                            color: Theme.accent
                            Behavior on height { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                            Behavior on opacity { NumberAnimation { duration: 150 } }
                        }

                        MouseArea {
                            id: rowMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: {
                                var fullObj = root.skillByKey[model.skillKey]
                                if (fullObj) root.selectSkill(fullObj)
                            }
                        }

                        ColumnLayout {
                            id: rowCol
                            anchors.fill: parent
                            anchors.margins: 9
                            spacing: 4

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6

                                Text {
                                    text: model.name
                                    font.pixelSize: 13
                                    font.weight: Font.DemiBold
                                    color: Theme.textPrimary
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }

                                Rectangle {
                                    radius: 999
                                    color: Theme.accentSoft
                                    implicitWidth: tokPill.implicitWidth + 10
                                    implicitHeight: 18
                                    Text {
                                        id: tokPill
                                        anchors.centerIn: parent
                                        text: root.formatTokens(model.token_count)
                                        font.pixelSize: 10
                                        font.weight: Font.Medium
                                        color: Theme.accent
                                    }
                                }

                                Rectangle {
                                    visible: model.is_restricted
                                    radius: 999
                                    color: Theme.warningSoft
                                    implicitWidth: 20
                                    implicitHeight: 20
                                    IconGlyph {
                                        anchors.centerIn: parent
                                        name: "warning"
                                        size: 12
                                        color: Theme.warning
                                    }
                                }

                                SoftSwitch {
                                    visible: (model.scope === "user" && !model.readonly) || model.is_companion === true
                                    checked: model.enabled
                                    onToggled: function(nextVal) {
                                        var fullObj = root.skillByKey[model.skillKey]
                                        if (fullObj) {
                                            root.requestAnimatedToggle(fullObj, nextVal)
                                        }
                                    }
                                }

                                SoftButton {
                                    visible: model.scope === "cross_platform" && platformInfo.write_supported === true
                                    text: "启用"
                                    variant: "primary"
                                    fontSize: 11
                                    horizontalPadding: 9
                                    verticalPadding: 2
                                    onClicked: {
                                        var fullObj = root.skillByKey[model.skillKey]
                                        if (fullObj) root.enableExternal(fullObj, false, "ask")
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6
                                Rectangle {
                                    radius: 5
                                    color: (model.scope === "cross_platform" || model.is_companion) ? Theme.accentSoft : Theme.glassBg
                                    implicitWidth: srcLbl.implicitWidth + 8
                                    implicitHeight: 17
                                    Text {
                                        id: srcLbl
                                        anchors.centerIn: parent
                                        text: model.source_label
                                        font.pixelSize: 10
                                        color: (model.scope === "cross_platform" || model.is_companion) ? Theme.accent : Theme.textSecondary
                                    }
                                }
                                Text {
                                    text: model.description
                                    font.pixelSize: 11
                                    color: Theme.textSecondary
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }
                        }
                    }

                    Text {
                        anchors.centerIn: parent
                        visible: skillListModel.count === 0
                        text: "暂无匹配的 Skill"
                        font.pixelSize: 12
                        color: Theme.textMuted
                    }
                }
            }

            // Right Detail Panel
            GlassCard {
                Layout.fillWidth: true
                Layout.fillHeight: true
                cornerRadius: Theme.liquidGlass ? 18 : 14
                liveRefract: true

                ColumnLayout {
                    id: detailContentCol
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10
                    visible: root.selectedSkill !== null
                    transform: Translate { id: detailTranslate; y: 0 }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            RowLayout {
                                spacing: 8
                                Text {
                                    text: root.selectedSkill ? root.selectedSkill.name : ""
                                    font.pixelSize: 16
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                                Rectangle {
                                    visible: root.selectedSkill !== null
                                    radius: 999
                                    color: Theme.accentSoft
                                    implicitWidth: sTag.implicitWidth + 10
                                    implicitHeight: 19
                                    Text {
                                        id: sTag
                                        anchors.centerIn: parent
                                        text: root.selectedSkill ? root.selectedSkill.source_label : ""
                                        font.pixelSize: 10
                                        color: Theme.accent
                                    }
                                }
                                Rectangle {
                                    visible: root.selectedDetail !== null
                                    radius: 999
                                    color: Theme.successSoft
                                    implicitWidth: detTok.implicitWidth + 10
                                    implicitHeight: 19
                                    Text {
                                        id: detTok
                                        anchors.centerIn: parent
                                        text: root.selectedDetail ? ("估算 " + root.formatTokens(root.selectedDetail.token_count)) : ""
                                        font.pixelSize: 10
                                        font.weight: Font.DemiBold
                                        color: Theme.success
                                    }
                                }
                            }
                            Text {
                                text: root.selectedSkill ? root.selectedSkill.skill_md_path : ""
                                font.pixelSize: 11
                                color: Theme.textMuted
                                elide: Text.ElideMiddle
                                Layout.fillWidth: true
                            }
                        }

                        IconButton {
                            visible: !(root.selectedSkill && root.selectedSkill.is_companion && !root.selectedSkill.enabled)
                            iconName: "folder"
                            tooltip: "在资源管理器中定位"
                            variant: "secondary"
                            onClicked: {
                                if (root.selectedSkill) Core.openInExplorer(root.selectedSkill.skill_md_path)
                            }
                        }

                        IconButton {
                            visible: root.selectedSkill && !root.selectedSkill.is_companion
                            iconName: "zip"
                            tooltip: "导出为 ZIP 压缩包"
                            variant: "secondary"
                            onClicked: {
                                if (!root.selectedSkill) return
                                var dest = Core.saveFile("导出 Skill 为 ZIP", "ZIP 压缩包 (*.zip)", root.selectedSkill.name + ".zip")
                                if (dest && dest.length > 0) {
                                    var res = Core.callCore("export_skill", {
                                        "skill_dir": root.selectedSkill.path,
                                        "dest_path": dest,
                                        "as_zip": true
                                    })
                                    if (res.ok) toastRequested("success", "已导出到: " + res.data.exported_path)
                                    else if (res.error) toastRequested("error", res.error.message)
                                }
                            }
                        }

                        IconButton {
                            visible: root.selectedSkill && !root.selectedSkill.is_companion
                            iconName: "download"
                            tooltip: "导出为文件夹"
                            variant: "secondary"
                            onClicked: {
                                if (!root.selectedSkill) return
                                var destDir = Core.pickFolder("选择导出目标文件夹")
                                if (destDir && destDir.length > 0) {
                                    var res = Core.callCore("export_skill", {
                                        "skill_dir": root.selectedSkill.path,
                                        "dest_path": destDir,
                                        "as_zip": false
                                    })
                                    if (res.ok) toastRequested("success", "已导出文件夹: " + res.data.exported_path)
                                    else if (res.error) toastRequested("error", res.error.message)
                                }
                            }
                        }
                    }

                    // Collapsible Regex Restriction Details (keeps reading pane spacious!)
                    CollapsibleSection {
                        visible: root.selectedDetail && root.selectedDetail.restriction && root.selectedDetail.restriction.matches.length > 0
                        Layout.fillWidth: true
                        title: (root.selectedDetail && root.selectedDetail.restriction) ? root.selectedDetail.restriction.warning_summary : ""
                        badgeText: ((root.selectedDetail && root.selectedDetail.restriction) ? root.selectedDetail.restriction.matches.length : 0) + " 处特征"
                        iconName: "warning"
                        accentFill: (root.selectedDetail && root.selectedDetail.restriction.is_restricted_for_current) ? Theme.warningSoft : Theme.accentSoft
                        expanded: false

                        Repeater {
                            model: (root.selectedDetail && root.selectedDetail.restriction) ? root.selectedDetail.restriction.matches : []
                            delegate: Text {
                                text: "• [" + modelData.target_platform + "] " + modelData.rule_name + " (第 " + modelData.line_number + " 行): " + modelData.matched_text
                                font.pixelSize: 11
                                color: Theme.textSecondary
                                wrapMode: Text.Wrap
                                Layout.fillWidth: true
                            }
                        }
                    }

                    MarkdownViewer {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        blocks: root.selectedDetail ? (root.selectedDetail.blocks || []) : []
                        renderedHtml: root.selectedDetail ? root.selectedDetail.rendered_html : ""
                        rawMarkdown: root.selectedDetail ? root.selectedDetail.raw_markdown : ""
                    }
                }

                Text {
                    anchors.centerIn: parent
                    visible: root.selectedSkill === null
                    text: "选择左侧 Skill 查看文档"
                    font.pixelSize: 13
                    color: Theme.textMuted
                }
            }
        }
    }
}
