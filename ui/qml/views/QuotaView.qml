import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import AgentManage

Item {
    id: root
    property string platformId: "antigravity"
    property var platformInfo: ({})
    property var quotaData: null
    property bool refreshing: false
    signal refreshLiveRequested()
    signal toastRequested(string kind, string text)

    property var tokenStats: null
    property int selectedPresetIdx: 0
    property int rangeDays: 30
    property string dshChartTab: "spend" // spend | balance
    property string skillChartMode: "pie" // pie | bar
    property real barsReveal: 1.0

    function replayAllCharts() {
        kpiEnterAnim.restart()
        barsRevealAnim.restart()
        trendChart.replayAnimation()
        contextPieChart.replayAnimation()
        if (skillChartMode === "pie") {
            skillPieChart.replayAnimation()
        } else {
            skillBarChart.replayAnimation()
        }
    }

    function refreshTokenStats() {
        var overrideMax = null
        if (tokenStats && tokenStats.model_presets && selectedPresetIdx >= 0 && selectedPresetIdx < tokenStats.model_presets.length) {
            overrideMax = tokenStats.model_presets[selectedPresetIdx].max_tokens
        }
        var payload = { "platform": platformId, "include_readonly": false }
        if (overrideMax !== null) payload["max_context_tokens"] = overrideMax
        var res = Core.callCore("get_platform_token_stats", payload)
        if (res.ok) {
            tokenStats = res.data
        }
    }

    onPlatformIdChanged: {
        selectedPresetIdx = 0
        tokenStats = null
        refreshTokenStats()
        kpiEnterAnim.restart()
    }
    onSkillChartModeChanged: {
        if (skillChartMode === "pie") {
            skillPieChart.replayAnimation()
        } else {
            skillBarChart.replayAnimation()
        }
    }
    Component.onCompleted: refreshTokenStats()

    ParallelAnimation {
        id: kpiEnterAnim
        NumberAnimation { target: kpiContentWrap; property: "opacity"; from: 0.25; to: 1.0; duration: 220; easing.type: Easing.OutCubic }
        NumberAnimation { target: kpiTranslate; property: "y"; from: 10; to: 0; duration: 220; easing.type: Easing.OutCubic }
    }

    NumberAnimation {
        id: barsRevealAnim
        target: root
        property: "barsReveal"
        from: 0.0
        to: 1.0
        duration: 420
        easing.type: Easing.OutCubic
    }

    function currentSummary() {
        if (!quotaData || !quotaData.summaries) return null
        for (var i = 0; i < quotaData.summaries.length; i++) {
            if (quotaData.summaries[i].platform === platformId) return quotaData.summaries[i]
        }
        return null
    }

    function sliceRange(arr) {
        if (!arr) return []
        if (rangeDays >= 9999 || arr.length <= rangeDays) return arr
        return arr.slice(arr.length - rangeDays)
    }

    function platformHistoryRecords() {
        if (!quotaData || !quotaData.recent_records) return []
        var out = []
        for (var i = 0; i < quotaData.recent_records.length; i++) {
            if (quotaData.recent_records[i].platform === platformId) out.push(quotaData.recent_records[i])
        }
        return out
    }

    function contextPieSlices() {
        if (!tokenStats || !tokenStats.context_slices) return []
        var out = []
        var arr = tokenStats.context_slices
        for (var i = 0; i < arr.length; i++) {
            var s = arr[i]
            var c = Theme.accent
            if (s.color_key === "violet") c = Theme.accentViolet
            else if (s.color_key === "cyan") c = Theme.accentSecondary
            else if (s.color_key === "muted") c = Theme.isDark ? "#283345" : "#DCE3EF"
            out.push({
                "label": s.label,
                "value": s.tokens,
                "color": c
            })
        }
        return out
    }

    function skillPieSlices() {
        if (!tokenStats || !tokenStats.skill_breakdown) return []
        var arr = tokenStats.skill_breakdown
        var palette = [Theme.accent, Theme.accentSecondary, Theme.accentViolet, Theme.success, Theme.warning, "#EC4899", "#14B8A6"]
        var out = []
        var otherSum = 0
        for (var i = 0; i < arr.length; i++) {
            if (i < 6) {
                out.push({
                    "label": arr[i].name,
                    "value": arr[i].token_count,
                    "color": palette[i % palette.length]
                })
            } else {
                otherSum += Number(arr[i].token_count || 0)
            }
        }
        if (otherSum > 0) {
            out.push({
                "label": "其他 (" + (arr.length - 6) + " 个)",
                "value": otherSum,
                "color": Theme.textMuted
            })
        }
        return out
    }

    function skillBarPoints() {
        if (!tokenStats || !tokenStats.skill_breakdown) return []
        var arr = tokenStats.skill_breakdown.slice(0, 12)
        var out = []
        for (var i = 0; i < arr.length; i++) {
            out.push({
                "date": arr[i].name,
                "value": arr[i].token_count,
                "label": arr[i].token_count + " tok"
            })
        }
        return out
    }

    function formatTokens(n) {
        var v = Number(n || 0)
        if (v >= 1000000) return (v / 1000000).toFixed(2) + "M"
        if (v >= 1000) return (v / 1000).toFixed(1) + "k"
        return String(v)
    }

    function formatCnTokens(n) {
        var v = Number(n || 0)
        if (v >= 100000000) return (v / 100000000).toFixed(2) + " 亿"
        if (v >= 10000) return (v / 10000).toFixed(1) + " 万"
        return String(v)
    }

    ScrollView {
        anchors.fill: parent
        contentWidth: availableWidth
        clip: true

        ColumnLayout {
            width: parent.width - 6
            spacing: 12

            // 1. Platform-Scoped Header Bar
            GlassCard {
                Layout.fillWidth: true
                implicitHeight: 52
                cornerRadius: 13

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 14
                    anchors.rightMargin: 12
                    spacing: 10

                    Image {
                        Layout.preferredWidth: 20
                        Layout.preferredHeight: 20
                        Layout.maximumWidth: 20
                        Layout.maximumHeight: 20
                        sourceSize: Qt.size(40, 40)
                        source: "image://platformicon/" + root.platformId + "?" + Core.iconRevision
                        fillMode: Image.PreserveAspectFit
                        smooth: true; mipmap: true
                    }

                    Text {
                        text: (root.platformInfo.short_name || root.platformId) + " 额度与上下文统计"
                        font.pixelSize: 14
                        font.bold: true
                        color: Theme.textPrimary
                    }

                    Item { Layout.fillWidth: true }

                    Text {
                        text: "上下文窗口:"
                        font.pixelSize: 11
                        color: Theme.textSecondary
                    }

                    ComboBox {
                        id: presetCombo
                        Layout.preferredWidth: 165
                        implicitHeight: 30
                        model: root.tokenStats ? (root.tokenStats.model_presets || []) : []
                        textRole: "name"
                        currentIndex: root.selectedPresetIdx
                        onActivated: function(idx) {
                            root.selectedPresetIdx = idx
                            root.refreshTokenStats()
                        }
                        background: Rectangle {
                            radius: 8
                            color: Theme.inputBg
                            border.width: 1
                            border.color: Theme.inputBorder
                        }
                        contentItem: Text {
                            leftPadding: 8
                            rightPadding: 20
                            text: presetCombo.displayText
                            font.pixelSize: 11
                            color: Theme.textPrimary
                            verticalAlignment: Text.AlignVCenter
                            elide: Text.ElideRight
                        }
                    }

                    SegmentedControl {
                        currentId: String(root.rangeDays)
                        itemHeight: 24
                        itemPadding: 9
                        items: [
                            { id: "7", label: "7天" },
                            { id: "30", label: "30天" },
                            { id: "9999", label: "全部" }
                        ]
                        onSelected: function(id) { root.rangeDays = Number(id) }
                    }

                    IconButton {
                        iconName: "refresh"
                        tooltip: "刷新实时额度与 Token 统计"
                        variant: "secondary"
                        spinning: root.refreshing
                        enabled: !root.refreshing
                        onClicked: {
                            root.refreshLiveRequested()
                            root.refreshTokenStats()
                        }
                    }
                }
            }

            // 2. Single-Platform Quota & Trend Section
            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                // Platform KPI Card (strictly for selected platformId!)
                GlassCard {
                    id: kpiCard
                    Layout.preferredWidth: 320
                    implicitHeight: 276
                    elevated: true
                    property var sum: root.currentSummary()

                    ColumnLayout {
                        id: kpiContentWrap
                        anchors.fill: parent
                        anchors.margins: 16
                        spacing: 10
                        transform: Translate { id: kpiTranslate; y: 0 }

                        // --- dsh KPI ---
                        ColumnLayout {
                            id: dshBox
                            visible: root.platformId === "dsh"
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            spacing: 8
                            property var dsh: kpiCard.sum ? kpiCard.sum.dsh : null

                            Text { text: "账户余额与消耗概览"; font.pixelSize: 12; font.weight: Font.DemiBold; color: Theme.textSecondary }
                            Text {
                                text: dshBox.dsh ? ("¥" + Number(dshBox.dsh.balance).toFixed(2)) : "--"
                                font.pixelSize: 30; font.bold: true; color: Theme.accent
                            }
                            Rectangle { Layout.fillWidth: true; height: 1; color: Theme.hairline }
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "今日消费"; font.pixelSize: 12; color: Theme.textSecondary }
                                Item { Layout.fillWidth: true }
                                Text { text: dshBox.dsh ? ("¥" + Number(dshBox.dsh.today_usage).toFixed(2)) : "--"; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "近 30 天累计"; font.pixelSize: 12; color: Theme.textSecondary }
                                Item { Layout.fillWidth: true }
                                Text { text: dshBox.dsh ? ("¥" + Number(dshBox.dsh.total_spend_30d).toFixed(2)) : "--"; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "历史总 Token"; font.pixelSize: 12; color: Theme.textSecondary }
                                Item { Layout.fillWidth: true }
                                Text { text: dshBox.dsh ? root.formatCnTokens(dshBox.dsh.total_tokens) : "--"; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
                            }
                            Item { Layout.fillHeight: true }
                            // dsh top models compact bars
                            Repeater {
                                model: (root.quotaData && root.quotaData.dsh_models) ? root.quotaData.dsh_models.slice(0, 2) : []
                                delegate: RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    Text { text: modelData.model; font.pixelSize: 11; color: Theme.textMuted; Layout.fillWidth: true; elide: Text.ElideRight }
                                    Text { text: Number(modelData.share_pct).toFixed(1) + "%"; font.pixelSize: 11; font.weight: Font.DemiBold; color: Theme.accent }
                                }
                            }
                        }

                        // --- Codex KPI ---
                        ColumnLayout {
                            id: cxBox
                            visible: root.platformId === "codex"
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            spacing: 10
                            property var cx: kpiCard.sum ? kpiCard.sum.codex : null

                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "订阅速率窗口"; font.pixelSize: 12; font.weight: Font.DemiBold; color: Theme.textSecondary; Layout.fillWidth: true }
                                Rectangle {
                                    radius: 999; color: Theme.accentSoft
                                    implicitWidth: plTxt.implicitWidth + 10; implicitHeight: 19
                                    Text { id: plTxt; anchors.centerIn: parent; text: (cxBox.cx && cxBox.cx.plan_type) ? cxBox.cx.plan_type : "codex"; font.pixelSize: 10; color: Theme.accent }
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true; spacing: 4
                                property real p5: (cxBox.cx && cxBox.cx.primary_used_pct !== null && cxBox.cx.primary_used_pct !== undefined) ? Number(cxBox.cx.primary_used_pct) : 0
                                RowLayout {
                                    Layout.fillWidth: true
                                    Text { text: "5 小时窗口已用"; font.pixelSize: 12; color: Theme.textPrimary }
                                    Item { Layout.fillWidth: true }
                                    Text { text: parent.parent.p5.toFixed(0) + "%"; font.pixelSize: 13; font.bold: true; color: Theme.accentSecondary }
                                }
                                Rectangle {
                                    Layout.fillWidth: true; height: 8; radius: 4; color: Theme.hairline
                                    Rectangle {
                                        height: parent.height; radius: 4
                                        width: Math.max(parent.width * Math.min(1.0, parent.parent.p5 / 100.0), parent.parent.p5 > 0 ? 6 : 0)
                                        color: parent.parent.p5 >= 85 ? Theme.danger : Theme.accentSecondary
                                        transform: Scale { origin.x: 0; xScale: root.barsReveal }
                                        Behavior on width { NumberAnimation { duration: 360; easing.type: Easing.OutCubic } }
                                    }
                                }
                                Text {
                                    visible: Boolean(cxBox.cx && cxBox.cx.primary_resets_at)
                                    text: "重置时间：" + ((cxBox.cx && cxBox.cx.primary_resets_at) ? cxBox.cx.primary_resets_at : "")
                                    font.pixelSize: 10; color: Theme.textMuted
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true; spacing: 4
                                property real p7: (cxBox.cx && cxBox.cx.secondary_used_pct !== null && cxBox.cx.secondary_used_pct !== undefined) ? Number(cxBox.cx.secondary_used_pct) : 0
                                RowLayout {
                                    Layout.fillWidth: true
                                    Text { text: "7 天窗口已用"; font.pixelSize: 12; color: Theme.textPrimary }
                                    Item { Layout.fillWidth: true }
                                    Text { text: parent.parent.p7.toFixed(0) + "%"; font.pixelSize: 13; font.bold: true; color: Theme.success }
                                }
                                Rectangle {
                                    Layout.fillWidth: true; height: 8; radius: 4; color: Theme.hairline
                                    Rectangle {
                                        height: parent.height; radius: 4
                                        width: Math.max(parent.width * Math.min(1.0, parent.parent.p7 / 100.0), parent.parent.p7 > 0 ? 6 : 0)
                                        color: parent.parent.p7 >= 85 ? Theme.danger : Theme.success
                                        transform: Scale { origin.x: 0; xScale: root.barsReveal }
                                        Behavior on width { NumberAnimation { duration: 360; easing.type: Easing.OutCubic } }
                                    }
                                }
                                Text {
                                    visible: Boolean(cxBox.cx && cxBox.cx.secondary_resets_at)
                                    text: "重置时间：" + ((cxBox.cx && cxBox.cx.secondary_resets_at) ? cxBox.cx.secondary_resets_at : "")
                                    font.pixelSize: 10; color: Theme.textMuted
                                }
                            }

                            Item { Layout.fillHeight: true }
                            Text {
                                text: kpiCard.sum ? kpiCard.sum.sub_text : ""
                                font.pixelSize: 11; color: Theme.textSecondary; wrapMode: Text.Wrap; Layout.fillWidth: true
                            }
                        }

                        // --- Antigravity KPI ---
                        ColumnLayout {
                            id: agyBox
                            visible: root.platformId === "antigravity"
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            spacing: 8
                            property var agy: kpiCard.sum ? kpiCard.sum.antigravity : null

                            RowLayout {
                                Layout.fillWidth: true
                                Text { text: "账户与本地会话活跃度"; font.pixelSize: 12; font.weight: Font.DemiBold; color: Theme.textSecondary; Layout.fillWidth: true }
                                Rectangle {
                                    radius: 999
                                    color: (kpiCard.sum && kpiCard.sum.available) ? Theme.successSoft : Theme.warningSoft
                                    implicitWidth: agTag.implicitWidth + 10; implicitHeight: 19
                                    Text {
                                        id: agTag; anchors.centerIn: parent
                                        text: kpiCard.sum ? kpiCard.sum.badge_text : "API Key"
                                        font.pixelSize: 10; font.weight: Font.DemiBold
                                        color: (kpiCard.sum && kpiCard.sum.available) ? Theme.success : Theme.warning
                                    }
                                }
                            }

                            Text {
                                text: agyBox.agy ? (agyBox.agy.sessions_30d + " 次对话") : "--"
                                font.pixelSize: 28; font.bold: true; color: Theme.accentViolet
                            }
                            Text {
                                text: agyBox.agy ? ("近 7 天活跃对话：" + agyBox.agy.sessions_7d + " 个") : ""
                                font.pixelSize: 12; color: Theme.textSecondary
                            }
                            Item { Layout.fillHeight: true }
                            Text {
                                text: (kpiCard.sum && kpiCard.sum.error_or_note) ? kpiCard.sum.error_or_note : "基于本地 brain 会话目录统计"
                                font.pixelSize: 11; color: Theme.textMuted; wrapMode: Text.Wrap; Layout.fillWidth: true
                            }
                        }
                    }
                }

                // Platform Trend Chart Card
                GlassCard {
                    Layout.fillWidth: true
                    implicitHeight: 276
                    elevated: true

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            Text {
                                text: {
                                    if (root.platformId === "dsh") return root.dshChartTab === "spend" ? "dsh 每日消费趋势 (¥)" : "dsh 每日余额变化曲线 (¥)"
                                    if (root.platformId === "codex") return "Codex 每日会话活跃趋势"
                                    return "Antigravity 每日会话活跃趋势"
                                }
                                font.pixelSize: 13
                                font.bold: true
                                color: Theme.textPrimary
                                Layout.fillWidth: true
                            }

                            SegmentedControl {
                                visible: root.platformId === "dsh"
                                currentId: root.dshChartTab
                                itemHeight: 24
                                itemPadding: 10
                                items: [
                                    { id: "spend", label: "每日消费" },
                                    { id: "balance", label: "余额曲线" }
                                ]
                                onSelected: function(id) { root.dshChartTab = id }
                            }
                        }

                        QuotaChart {
                            id: trendChart
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            points: {
                                if (!root.quotaData) return []
                                if (root.platformId === "dsh") {
                                    return root.sliceRange(root.dshChartTab === "spend" ? root.quotaData.dsh_daily_spend : root.quotaData.dsh_daily_balance)
                                }
                                if (root.platformId === "codex") return root.sliceRange(root.quotaData.codex_daily_sessions)
                                return root.sliceRange(root.quotaData.antigravity_daily_sessions)
                            }
                            chartType: (root.platformId === "dsh" && root.dshChartTab === "balance") ? "area" : "bar"
                            valuePrefix: root.platformId === "dsh" ? "¥" : ""
                            valueSuffix: root.platformId === "dsh" ? "" : " 次"
                            lineColor: {
                                if (root.platformId === "dsh") return root.dshChartTab === "balance" ? Theme.success : Theme.accent
                                if (root.platformId === "codex") return Theme.accentSecondary
                                return Theme.accentViolet
                            }
                        }
                    }
                }
            }

            // 3. Context Token Allocation & System Prompt Split + Skill Token Breakdown
            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                // Left Card: Max Context Token PieChart + System Prompt Persona vs Non-Persona Bar
                GlassCard {
                    Layout.fillWidth: true
                    implicitHeight: 332
                    elevated: true

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 10

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                text: "模型最大上下文 Token 占比"
                                font.pixelSize: 13; font.bold: true; color: Theme.textPrimary
                                Layout.fillWidth: true
                            }
                            Text {
                                text: root.tokenStats
                                    ? ("已配置占用 " + root.formatTokens(root.tokenStats.system_prompt_total_tokens + root.tokenStats.enabled_skills_total_tokens) + " / " + root.formatTokens(root.tokenStats.max_context_tokens))
                                    : ""
                                font.pixelSize: 11
                                color: Theme.textSecondary
                            }
                        }

                        PieChart {
                            id: contextPieChart
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            slices: root.contextPieSlices()
                            centerTitle: root.tokenStats ? root.formatTokens(root.tokenStats.system_prompt_total_tokens + root.tokenStats.enabled_skills_total_tokens) : "--"
                            centerSubtitle: "提示词+Skills"
                        }

                        // System Prompt Internal Split Bar (Persona vs Base Non-Persona)
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: spCol.implicitHeight + 14
                            radius: 10
                            color: Theme.glassSubtle
                            border.width: 1
                            border.color: Theme.hairline

                            ColumnLayout {
                                id: spCol
                                anchors.fill: parent
                                anchors.margins: 8
                                spacing: 5

                                property int spTotal: root.tokenStats ? root.tokenStats.system_prompt_total_tokens : 0
                                property int spBase: root.tokenStats ? root.tokenStats.system_prompt_base_tokens : 0
                                property int spPersona: root.tokenStats ? root.tokenStats.system_prompt_persona_tokens : 0
                                property real personaPct: root.tokenStats ? root.tokenStats.system_prompt_persona_pct : 0
                                property real basePct: root.tokenStats ? root.tokenStats.system_prompt_base_pct : 0

                                RowLayout {
                                    Layout.fillWidth: true
                                    Text {
                                        text: "系统提示词内部构成 (" + root.formatTokens(spCol.spTotal) + " tok)"
                                        font.pixelSize: 11; font.weight: Font.DemiBold; color: Theme.textPrimary
                                    }
                                    Item { Layout.fillWidth: true }
                                    Text {
                                        text: "非人设 " + spCol.basePct.toFixed(1) + "%  ·  人设 " + spCol.personaPct.toFixed(1) + "%"
                                        font.pixelSize: 11; color: Theme.textSecondary
                                    }
                                }

                                // Dual-segment stacked bar
                                Rectangle {
                                    Layout.fillWidth: true
                                    height: 10
                                    radius: 5
                                    color: Theme.hairline
                                    clip: true

                                    Row {
                                        anchors.fill: parent
                                        transform: Scale { origin.x: 0; xScale: root.barsReveal }
                                        Rectangle {
                                            height: parent.height
                                            width: spCol.spTotal > 0 ? parent.width * (spCol.spBase / spCol.spTotal) : 0
                                            color: Theme.accent
                                            Behavior on width { NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }
                                        }
                                        Rectangle {
                                            height: parent.height
                                            width: spCol.spTotal > 0 ? parent.width * (spCol.spPersona / spCol.spTotal) : 0
                                            color: Theme.accentViolet
                                            Behavior on width { NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }
                                        }
                                    }
                                }

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 12
                                    RowLayout {
                                        spacing: 5
                                        Rectangle { width: 8; height: 8; radius: 4; color: Theme.accent }
                                        Text { text: "原版规则/非人设: " + spCol.spBase + " tok"; font.pixelSize: 10; color: Theme.textSecondary }
                                    }
                                    RowLayout {
                                        spacing: 5
                                        Rectangle { width: 8; height: 8; radius: 4; color: Theme.accentViolet }
                                        Text { text: "注入人设: " + spCol.spPersona + " tok"; font.pixelSize: 10; color: Theme.textSecondary }
                                    }
                                    Item { Layout.fillWidth: true }
                                }
                            }
                        }
                    }
                }

                // Right Card: Enabled Skills Token Breakdown (Pie <-> Bar switcher!)
                GlassCard {
                    Layout.fillWidth: true
                    implicitHeight: 332
                    elevated: true

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 10

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            Text {
                                text: "已启用 Skill Token 占用"
                                font.pixelSize: 13; font.bold: true; color: Theme.textPrimary
                                Layout.fillWidth: true
                            }
                            Text {
                                text: root.tokenStats
                                    ? (root.tokenStats.enabled_skills_count + " 项 · 共 " + root.formatTokens(root.tokenStats.enabled_skills_total_tokens) + " tok")
                                    : ""
                                font.pixelSize: 11; color: Theme.textSecondary
                            }
                            SegmentedControl {
                                currentId: root.skillChartMode
                                itemHeight: 24
                                itemPadding: 10
                                items: [
                                    { id: "pie", label: "饼图" },
                                    { id: "bar", label: "柱形图" }
                                ]
                                onSelected: function(id) { root.skillChartMode = id }
                            }
                        }

                        // Animated Pie <-> Bar transition stage
                        Item {
                            id: skillChartStage
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true

                            PieChart {
                                id: skillPieChart
                                anchors.fill: parent
                                property bool isActive: root.skillChartMode === "pie"
                                x: isActive ? 0 : -18
                                scale: isActive ? 1.0 : 0.94
                                opacity: isActive ? 1.0 : 0.0
                                visible: opacity > 0.01
                                enabled: isActive
                                slices: root.skillPieSlices()
                                centerTitle: root.tokenStats ? root.formatTokens(root.tokenStats.enabled_skills_total_tokens) : "--"
                                centerSubtitle: "Skill 总计"
                                emptyText: "当前平台无已启用 Skill"

                                Behavior on x { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                                Behavior on scale { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                                Behavior on opacity { NumberAnimation { duration: 240; easing.type: Easing.OutCubic } }
                            }

                            QuotaChart {
                                id: skillBarChart
                                anchors.fill: parent
                                property bool isActive: root.skillChartMode === "bar"
                                x: isActive ? 0 : 18
                                scale: isActive ? 1.0 : 0.94
                                opacity: isActive ? 1.0 : 0.0
                                visible: opacity > 0.01
                                enabled: isActive
                                points: root.skillBarPoints()
                                chartType: "bar"
                                valuePrefix: ""
                                valueSuffix: " tok"
                                lineColor: Theme.accentSecondary
                                emptyText: "当前平台无已启用 Skill"

                                Behavior on x { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                                Behavior on scale { NumberAnimation { duration: 260; easing.type: Easing.OutCubic } }
                                Behavior on opacity { NumberAnimation { duration: 240; easing.type: Easing.OutCubic } }
                            }
                        }
                    }
                }
            }

            // 4. Collapsible Platform-Specific Snapshot History
            CollapsibleSection {
                Layout.fillWidth: true
                title: (root.platformInfo.short_name || root.platformId) + " 历史采样快照"
                subtitle: "仅显示当前选中平台的本地采样记录"
                iconName: "history"
                badgeText: root.platformHistoryRecords().length + " 条"
                expanded: false

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Repeater {
                        model: root.platformHistoryRecords().slice(0, 15)
                        delegate: Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 30
                            radius: 8
                            color: Theme.glassSubtle
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 10
                                spacing: 10
                                Text {
                                    text: {
                                        if (modelData.platform === "codex") {
                                            return "5h: " + (modelData.primary_pct !== undefined ? Number(modelData.primary_pct).toFixed(0) : "-") + "%  |  7d: " + (modelData.secondary_pct !== undefined ? Number(modelData.secondary_pct).toFixed(0) : "-") + "%"
                                        }
                                        return "余额: ¥" + (modelData.balance !== undefined ? Number(modelData.balance).toFixed(2) : "-") + "  |  当日消费: ¥" + (modelData.today_usage !== undefined ? Number(modelData.today_usage).toFixed(2) : "0.00")
                                    }
                                    font.pixelSize: 11
                                    color: Theme.textPrimary
                                    Layout.fillWidth: true
                                }
                                Text {
                                    text: String(modelData.ts || "").replace("T", " ").slice(0, 19)
                                    font.pixelSize: 10
                                    color: Theme.textMuted
                                }
                            }
                        }
                    }
                    Text {
                        visible: root.platformHistoryRecords().length === 0
                        text: "该平台暂无历史采样快照"
                        font.pixelSize: 11
                        color: Theme.textMuted
                    }
                }
            }
        }
    }
}
