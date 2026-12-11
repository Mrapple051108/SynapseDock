import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import AgentManage

Item {
    id: root

    property string platformId: "antigravity"
    property var allPlatforms: []
    property Item modalOverlayParent: null
    property Item blurSourceItem: null

    signal toastRequested(string kind, string text)

    // Level 1 Overview State
    property var overviewData: null
    property var daemonInfo: ({})
    property var modelsList: []
    property var librariesList: []
    property bool anyModelDownloading: false

    // Level 2 Single-Library Workbench State
    property var selectedLibrary: null
    property bool inDetailMode: false
    property string detailTab: "nodes" // nodes | playground | clusters | permissions

    // Tab 0: Paginated Nodes + Full Node Detail
    property var nodesList: []
    property int nodesTotal: 0
    property int currentPage: 1
    property int pageSize: 20
    property string nodeSearch: ""
    property string nodeStatusFilter: "active"
    property string nodeSortBy: "updated_at"
    property var selectedNodeDetail: null
    property bool editingNode: false

    // Tab 1: Retrieval Playground
    property var queryResult: null
    property string pgMode: "hybrid"
    property string pgMatchType: "contains"
    property string pgRerank: "auto"
    property int pgTopK: 5
    property bool pgIncludeAssoc: true
    property string pgSortBy: "score"

    // Tab 2: 2D PCA Cluster Visualization
    property var clusterVisData: null
    property bool visIncludeLastQuery: true

    // Confirm Modal State
    property string confirmTitle: ""
    property string confirmMessage: ""
    property var confirmCallback: null

    function formatTs(ts) {
        if (!ts || Number(ts) <= 0) return "—"
        var d = new Date(Number(ts) * 1000)
        function pad(n) { return n < 10 ? ("0" + n) : String(n) }
        return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate())
            + " " + pad(d.getHours()) + ":" + pad(d.getMinutes())
    }

    function formatBytes(b) {
        var v = Number(b || 0)
        if (v >= 1024 * 1024 * 1024) return (v / (1024 * 1024 * 1024)).toFixed(2) + " GB"
        if (v >= 1024 * 1024) return (v / (1024 * 1024)).toFixed(1) + " MB"
        if (v >= 1024) return (v / 1024).toFixed(0) + " KB"
        return v + " B"
    }

    function effectivenessText(pct) {
        if (pct === null || pct === undefined) return "—"
        return Number(pct).toFixed(1) + "%"
    }

    function effectivenessColor(pct) {
        if (pct === null || pct === undefined) return Theme.textMuted
        var v = Number(pct)
        if (v >= 60) return Theme.success
        if (v >= 25) return Theme.warning
        return Theme.danger
    }

    function effectivenessBg(pct) {
        if (pct === null || pct === undefined) return Theme.glassBg
        var v = Number(pct)
        if (v >= 60) return Theme.successSoft
        if (v >= 25) return Theme.warningSoft
        return Theme.dangerSoft
    }

    function librariesOfType(t) {
        var out = []
        for (var i = 0; i < librariesList.length; i++) {
            if (librariesList[i].lib_type === t) out.push(librariesList[i])
        }
        return out
    }

    function bindingFor(lib, pid) {
        if (!lib || !lib.bindings) return null
        for (var i = 0; i < lib.bindings.length; i++) {
            if (lib.bindings[i].platform_id === pid) return lib.bindings[i]
        }
        return null
    }

    function isActiveForCurrentPlatform(lib) {
        var b = bindingFor(lib, root.platformId)
        return !!(b && b.is_active && b.is_allowed)
    }

    function isAllowedForCurrentPlatform(lib) {
        var b = bindingFor(lib, root.platformId)
        return !!(b && b.is_allowed)
    }

    function refreshOverview() {
        var res = Core.callCore("rag_get_overview", {})
        if (res.ok && res.data) {
            overviewData = res.data
            daemonInfo = res.data.daemon || ({})
            modelsList = res.data.models || []
            librariesList = res.data.libraries || []
            updateDownloadPolling()
            if (selectedLibrary) {
                var found = null
                for (var i = 0; i < librariesList.length; i++) {
                    if (librariesList[i].id === selectedLibrary.id) {
                        found = librariesList[i]
                        break
                    }
                }
                selectedLibrary = found
                if (found) syncPermissionsFields()
            }
        } else if (res.error) {
            toastRequested("error", res.error.message || "加载 RAG 总览失败")
        }
    }

    function updateDownloadPolling() {
        var active = false
        for (var i = 0; i < modelsList.length; i++) {
            if (modelsList[i].phase === "downloading") {
                active = true
                break
            }
        }
        anyModelDownloading = active
    }

    Timer {
        id: downloadPollTimer
        interval: 700
        repeat: true
        running: root.anyModelDownloading
        onTriggered: {
            var res = Core.callCore("rag_model_status", {})
            if (res.ok && res.data) {
                root.modelsList = res.data
                var stillRunning = false
                for (var i = 0; i < res.data.length; i++) {
                    if (res.data[i].phase === "downloading") stillRunning = true
                }
                if (!stillRunning) {
                    root.anyModelDownloading = false
                    root.refreshOverview()
                }
            }
        }
    }

    function startModelDownload(modelKey) {
        var res = Core.callCore("rag_start_model_download", { "model_key": modelKey })
        if (res.ok) {
            toastRequested("info", "已开始下载模型 (" + modelKey + ")，来源镜像站并支持断点防损坏写入")
            anyModelDownloading = true
            refreshOverview()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function cancelModelDownload(modelKey) {
        Core.callCore("rag_cancel_model_download", { "model_key": modelKey })
        toastRequested("info", "已请求取消下载")
        refreshOverview()
    }

    function pickCustomModelDir(modelKey) {
        var dir = Core.pickFolder("选择本地 ONNX 模型文件夹（含 config.json、tokenizer.json 与 .onnx）", "")
        if (!dir || dir.length === 0) return
        var res = Core.callCore("rag_set_model_dir", { "model_key": modelKey, "dir": dir })
        if (res.ok) {
            toastRequested("success", "已绑定本地模型目录并重新探测")
            refreshOverview()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function toggleActiveLibrary(lib, nextActive) {
        var res = Core.callCore("rag_set_active_library", {
            "platform_id": root.platformId,
            "lib_type": lib.lib_type,
            "library_id": lib.id,
            "active": nextActive
        })
        if (res.ok) {
            toastRequested("success", nextActive
                ? ("已为 " + root.platformId + " 激活「" + lib.name + "」（同类型其他库已自动停用）")
                : ("已停用「" + lib.name + "」"))
            refreshOverview()
        } else if (res.error) {
            toastRequested("error", res.error.message)
            refreshOverview()
        }
    }

    Timer {
        id: closeDetailTimer
        interval: 230
        repeat: false
        onTriggered: {
            if (!root.inDetailMode) {
                root.selectedLibrary = null
                root.refreshOverview()
                Theme.notifySceneChanged()
            }
        }
    }

    function openLibrary(lib) {
        closeDetailTimer.stop()
        selectedLibrary = lib
        detailTab = "nodes"
        currentPage = 1
        selectedNodeDetail = null
        editingNode = false
        queryResult = null
        clusterVisData = null
        syncPermissionsFields()
        refreshNodes()
        inDetailMode = true
        Theme.notifySceneChanged()
    }

    function closeLibrary() {
        inDetailMode = false
        closeDetailTimer.restart()
    }

    function switchDetailTab(nextTab) {
        if (detailTab !== nextTab) {
            detailTab = nextTab
            detailTabAnim.restart()
        }
        if (nextTab === "nodes") refreshNodes()
        else if (nextTab === "clusters") refreshClusterVis()
        else if (nextTab === "permissions") syncPermissionsFields()
    }

    function refreshNodes() {
        if (!selectedLibrary) return
        var res = Core.callCore("rag_list_nodes_paginated", {
            "library_id": selectedLibrary.id,
            "page": currentPage,
            "page_size": pageSize,
            "search": nodeSearch,
            "status": nodeStatusFilter,
            "sort_by": nodeSortBy,
            "sort_order": "desc"
        })
        if (res.ok && res.data) {
            nodesList = res.data.items || []
            nodesTotal = Number(res.data.total || 0)
            if (selectedNodeDetail) {
                loadNodeDetail(selectedNodeDetail.id, false)
            } else if (nodesList.length > 0) {
                loadNodeDetail(nodesList[0].id, false)
            }
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function loadNodeDetail(nodeId, switchToNodesTab) {
        if (!selectedLibrary) return
        var prevId = selectedNodeDetail ? selectedNodeDetail.id : -1
        if (switchToNodesTab && detailTab !== "nodes") {
            detailTab = "nodes"
            detailTabAnim.restart()
        }
        var res = Core.callCore("rag_get_node_detail", {
            "library_id": selectedLibrary.id,
            "id": nodeId
        })
        if (res.ok && res.data) {
            selectedNodeDetail = res.data
            editingNode = false
            if (prevId !== nodeId) nodeDetailAnim.restart()
        } else {
            selectedNodeDetail = null
        }
    }

    function beginEditNode() {
        if (!selectedNodeDetail) return
        editContentArea.text = selectedNodeDetail.content || ""
        editSubjectField.text = selectedNodeDetail.subject || ""
        editFactKeyField.text = selectedNodeDetail.fact_key || ""
        editScopeField.text = selectedNodeDetail.scope || "global"
        editTagsField.text = (selectedNodeDetail.tags || []).join(", ")
        editEntitiesField.text = (selectedNodeDetail.entities || []).join(", ")
        editWeightField.text = String(selectedNodeDetail.weight || 1.0)
        editNoteField.text = ""
        editingNode = true
    }

    function parseCsvList(txt) {
        var out = []
        var parts = (txt || "").split(",")
        for (var i = 0; i < parts.length; i++) {
            var s = parts[i].trim()
            if (s.length > 0) out.push(s)
        }
        return out
    }

    function saveEditedNode() {
        if (!selectedLibrary || !selectedNodeDetail) return
        var res = Core.callCore("rag_edit_node", {
            "library_id": selectedLibrary.id,
            "id": selectedNodeDetail.id,
            "content": editContentArea.text,
            "subject": editSubjectField.text.trim(),
            "fact_key": editFactKeyField.text.trim(),
            "scope": editScopeField.text.trim() || "global",
            "tags": parseCsvList(editTagsField.text),
            "entities": parseCsvList(editEntitiesField.text),
            "weight": Number(editWeightField.text) || 1.0,
            "change_note": editNoteField.text.trim()
        })
        if (res.ok) {
            editingNode = false
            toastRequested("success", "已保存节点修改并记入修改历史")
            refreshNodes()
            refreshOverview()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function askConfirm(title, message, cb) {
        confirmTitle = title
        confirmMessage = message
        confirmCallback = cb
        confirmModal.open = true
    }

    function runPlaygroundQuery() {
        if (!selectedLibrary) return
        var q = pgQueryField.text.trim()
        if (q.length === 0) {
            toastRequested("warning", "请输入测试检索语句")
            return
        }
        var payload = {
            "library_id": selectedLibrary.id,
            "lib_type": selectedLibrary.lib_type,
            "query": q,
            "mode": pgMode,
            "top_k": pgTopK,
            "include_associations": pgIncludeAssoc,
            "rerank": pgRerank,
            "sort_by": pgSortBy,
            "sort_order": "desc",
            "compact": false
        }
        if (pgMode === "hard_match") {
            payload["hard_match"] = {
                "match_type": pgMatchType,
                "case_sensitive": false,
                "fields": ["content", "subject", "fact_key", "entities", "tags"]
            }
        }
        var res = Core.callCore("rag_test_query", payload)
        if (res.ok) {
            queryResult = res.data
            pgResultAnim.restart()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function refreshClusterVis() {
        if (!selectedLibrary) return
        var res = Core.callCore("rag_cluster_vis", {
            "library_id": selectedLibrary.id,
            "max_points": 600,
            "include_last_query": visIncludeLastQuery
        })
        if (res.ok) {
            clusterVisData = res.data
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function rebuildCurrentLibrary() {
        if (!selectedLibrary) return
        var res = Core.callCore("rag_rebuild_library", { "library_id": selectedLibrary.id })
        if (res.ok) {
            toastRequested("success", "已完成全量球面 KMeans 聚类与 1-hop 联想图重建")
            refreshOverview()
            refreshClusterVis()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function exportCurrentLibrary() {
        if (!selectedLibrary) return
        var dest = Core.saveFile("导出知识库 JSON", "JSON Files (*.json)", selectedLibrary.id + ".json")
        if (!dest || dest.length === 0) return
        var res = Core.callCore("rag_export_json", {
            "library_id": selectedLibrary.id,
            "dest_path": dest,
            "include_archived": false
        })
        if (res.ok && res.data) {
            toastRequested("success", "已导出 " + res.data.count + " 条记录至 " + dest)
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function importIntoCurrentLibrary() {
        if (!selectedLibrary) return
        var src = Core.pickFile("选择要导入的 JSON 文件", "JSON Files (*.json)", "")
        if (!src || src.length === 0) return
        var res = Core.callCore("rag_import_json", {
            "library_id": selectedLibrary.id,
            "src_path": src
        })
        if (res.ok && res.data) {
            var count = res.data.results ? res.data.results.length : 0
            toastRequested("success", "已导入 " + count + " 条记录到当前知识库")
            refreshOverview()
            refreshNodes()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function syncPermissionsFields() {
        if (!selectedLibrary) return
        libMetaNameField.text = selectedLibrary.name || ""
        libMetaDescField.text = selectedLibrary.description || ""
        var sc = selectedLibrary.scoring || ({})
        wRerankField.text = String(sc.w_rerank !== undefined ? sc.w_rerank : 0.32)
        wDenseField.text = String(sc.w_dense !== undefined ? sc.w_dense : 0.19)
        wBm25Field.text = String(sc.w_bm25 !== undefined ? sc.w_bm25 : 0.38)
        wRecencyField.text = String(sc.w_recency !== undefined ? sc.w_recency : 0.05)
        wFeedbackField.text = String(sc.w_feedback !== undefined ? sc.w_feedback : 0.03)
        wManualField.text = String(sc.w_manual !== undefined ? sc.w_manual : 0.03)
        halfLifeField.text = String(sc.half_life_days !== undefined ? sc.half_life_days : 180)
        exactFloorField.text = String(sc.exact_key_floor !== undefined ? sc.exact_key_floor : 0.80)
    }

    function saveLibraryMetaAndScoring(resetDefault) {
        if (!selectedLibrary) return
        var sc = Object.assign({}, selectedLibrary.scoring || ({}))
        if (resetDefault) {
            if (selectedLibrary.lib_type === "tips") {
                sc.w_rerank = 0.32; sc.w_dense = 0.19; sc.w_bm25 = 0.38; sc.w_recency = 0.05
                sc.w_feedback = 0.03; sc.w_manual = 0.03; sc.half_life_days = 180; sc.exact_key_floor = 0.80
            } else {
                sc.w_rerank = 0.38; sc.w_dense = 0.31; sc.w_bm25 = 0.15; sc.w_recency = 0.10
                sc.w_feedback = 0.03; sc.w_manual = 0.03; sc.half_life_days = 90; sc.exact_key_floor = 0.0
            }
        } else {
            sc.w_rerank = Number(wRerankField.text) || 0
            sc.w_dense = Number(wDenseField.text) || 0
            sc.w_bm25 = Number(wBm25Field.text) || 0
            sc.w_recency = Number(wRecencyField.text) || 0
            sc.w_feedback = Number(wFeedbackField.text) || 0
            sc.w_manual = Number(wManualField.text) || 0
            sc.half_life_days = Math.max(1, Number(halfLifeField.text) || 90)
            sc.exact_key_floor = Math.max(0, Math.min(1, Number(exactFloorField.text) || 0))
        }
        var res = Core.callCore("rag_update_library", {
            "library_id": selectedLibrary.id,
            "name": libMetaNameField.text.trim(),
            "description": libMetaDescField.text.trim(),
            "scoring": sc
        })
        if (res.ok) {
            toastRequested("success", resetDefault ? "已恢复默认混合打分权重" : "已保存知识库信息与打分权重")
            refreshOverview()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function updatePlatformBinding(pid, isAllowed, isActive, permMask) {
        if (!selectedLibrary) return
        var res = Core.callCore("rag_set_binding", {
            "library_id": selectedLibrary.id,
            "platform_id": pid,
            "is_allowed": isAllowed,
            "is_active": isActive,
            "perm_mask": permMask
        })
        if (res.ok) {
            refreshOverview()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    Component.onCompleted: {
        if (modalOverlayParent) {
            securityModal.parent = modalOverlayParent
            createLibModal.parent = modalOverlayParent
            addNodeModal.parent = modalOverlayParent
            confirmModal.parent = modalOverlayParent
        }
        refreshOverview()
    }

    // ==================== LEVEL 1: OVERVIEW ====================
    ColumnLayout {
        id: overviewPane
        anchors.fill: parent
        spacing: 12
        opacity: root.inDetailMode ? 0.0 : 1.0
        scale: root.inDetailMode ? 0.965 : 1.0
        visible: opacity > 0.01
        enabled: !root.inDetailMode
        transform: Translate {
            y: root.inDetailMode ? -10 : 0
            Behavior on y { NumberAnimation { duration: 250; easing.type: Easing.OutCubic } }
        }
        Behavior on opacity { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
        Behavior on scale { NumberAnimation { duration: 250; easing.type: Easing.OutCubic } }

        // Top Engine Status + Dual ONNX Model Download Strip
        GlassCard {
            Layout.fillWidth: true
            implicitHeight: engineStripCol.implicitHeight + 24
            elevated: true
            liveRefract: true
            cornerRadius: 16

            ColumnLayout {
                id: engineStripCol
                anchors.fill: parent
                anchors.margins: 12
                spacing: 10

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    Rectangle {
                        width: 9; height: 9; radius: 4.5
                        color: root.daemonInfo && root.daemonInfo.running ? Theme.success : Theme.warning
                    }
                    Text {
                        text: root.daemonInfo && root.daemonInfo.running
                            ? ("常驻 RAG 引擎运行中 · " + (root.daemonInfo.local_endpoint || ""))
                            : "RAG 引擎就绪（按需启动）"
                        font.pixelSize: 13
                        font.bold: true
                        color: Theme.textPrimary
                    }
                    Rectangle {
                        radius: 999
                        color: Theme.accentSoft
                        implicitWidth: spLbl.implicitWidth + 12
                        implicitHeight: 20
                        Text {
                            id: spLbl
                            anchors.centerIn: parent
                            text: (root.daemonInfo && root.daemonInfo.embed_space) ? root.daemonInfo.embed_space : "lexical-fnv1a:512"
                            font.pixelSize: 10
                            font.family: "Consolas"
                            color: Theme.accent
                        }
                    }
                    Rectangle {
                        visible: !!(root.daemonInfo && root.daemonInfo.lan_endpoint)
                        radius: 999
                        color: Theme.warningSoft
                        implicitWidth: lanBadge.implicitWidth + 12
                        implicitHeight: 20
                        Text {
                            id: lanBadge
                            anchors.centerIn: parent
                            text: "LAN: " + (root.daemonInfo.lan_endpoint || "")
                            font.pixelSize: 10
                            color: Theme.warning
                        }
                    }

                    Item { Layout.fillWidth: true }

                    SoftButton {
                        text: "局域网与密钥 (" + ((root.overviewData && root.overviewData.active_key_count) || 0) + ")"
                        variant: "secondary"
                        fontSize: 11
                        onClicked: securityModal.openModal()
                    }
                    SoftButton {
                        text: "+ 新建知识库"
                        variant: "primary"
                        fontSize: 11
                        onClicked: {
                            newLibNameField.text = ""
                            newLibDescField.text = ""
                            createLibModal.open = true
                        }
                    }
                    IconButton {
                        iconName: "refresh"
                        tooltip: "刷新模型与知识库状态"
                        variant: "ghost"
                        onClicked: root.refreshOverview()
                    }
                }

                // Two Independent ONNX Model Cards (Zero Bundling)
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10

                    Repeater {
                        model: root.modelsList
                        delegate: Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: mCol.implicitHeight + 18
                            radius: 12
                            color: Theme.glassSubtle
                            border.width: 1
                            border.color: modelData.ready ? Qt.rgba(Theme.success.r, Theme.success.g, Theme.success.b, 0.35) : Theme.hairline

                            ColumnLayout {
                                id: mCol
                                anchors.fill: parent
                                anchors.margins: 9
                                spacing: 6

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    Text {
                                        text: modelData.label || modelData.model_key
                                        font.pixelSize: 12
                                        font.bold: true
                                        color: Theme.textPrimary
                                        Layout.fillWidth: true
                                        elide: Text.ElideRight
                                    }
                                    Rectangle {
                                        radius: 999
                                        implicitWidth: mSt.implicitWidth + 12
                                        implicitHeight: 19
                                        color: modelData.ready ? Theme.successSoft : (modelData.phase === "downloading" ? Theme.accentSoft : Theme.warningSoft)
                                        Text {
                                            id: mSt
                                            anchors.centerIn: parent
                                            text: modelData.ready
                                                ? ("已就绪 · " + root.formatBytes(modelData.total_bytes_on_disk))
                                                : (modelData.phase === "downloading"
                                                    ? ("下载中 " + (modelData.percent !== null && modelData.percent !== undefined ? Math.round(modelData.percent) + "%" : ""))
                                                    : "未安装（词法降级）")
                                            font.pixelSize: 10
                                            font.weight: Font.DemiBold
                                            color: modelData.ready ? Theme.success : (modelData.phase === "downloading" ? Theme.accent : Theme.warning)
                                        }
                                    }
                                }

                                // Progress bar while downloading
                                Rectangle {
                                    visible: modelData.phase === "downloading"
                                    Layout.fillWidth: true
                                    height: 5
                                    radius: 2.5
                                    color: Theme.hairline
                                    Rectangle {
                                        height: parent.height
                                        radius: 2.5
                                        color: Theme.accent
                                        width: parent.width * Math.max(0.05, Math.min(1.0, Number(modelData.percent || 0) / 100.0))
                                        Behavior on width { NumberAnimation { duration: 200 } }
                                    }
                                }

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    Text {
                                        text: modelData.phase === "downloading"
                                            ? ((modelData.current_file || "") + " · " + root.formatBytes(modelData.downloaded_bytes))
                                            : (modelData.error ? ("错误: " + modelData.error)
                                                : (modelData.local_dir || "点击右侧按钮自动拉取或指定已有目录"))
                                        font.pixelSize: 10
                                        color: modelData.error ? Theme.danger : Theme.textSecondary
                                        elide: Text.ElideMiddle
                                        Layout.fillWidth: true
                                    }
                                    SoftButton {
                                        visible: modelData.phase !== "downloading"
                                        text: modelData.ready ? "重新拉取" : (modelData.model_key === "embed" ? "下载 Embedding" : "下载 Reranker")
                                        variant: modelData.ready ? "secondary" : "primary"
                                        fontSize: 10
                                        horizontalPadding: 9
                                        verticalPadding: 2
                                        onClicked: root.startModelDownload(modelData.model_key)
                                    }
                                    SoftButton {
                                        visible: modelData.phase === "downloading"
                                        text: "取消"
                                        variant: "danger"
                                        fontSize: 10
                                        horizontalPadding: 9
                                        verticalPadding: 2
                                        onClicked: root.cancelModelDownload(modelData.model_key)
                                    }
                                    IconButton {
                                        iconName: "folder"
                                        tooltip: "指定已有本地 ONNX 模型文件夹"
                                        variant: "secondary"
                                        buttonSize: 24
                                        iconSize: 13
                                        onClicked: root.pickCustomModelDir(modelData.model_key)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Dual-Column Library Wall: Tips (Left) | Notes (Right)
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 12

            Repeater {
                model: [
                    {
                        type: "tips",
                        title: "Tips 事实与路径库",
                        subtitle: "SSH 主机/密钥位置、项目目录、已验证命令与环境线索（当前平台 " + root.platformId + " 同类仅激活 1 个）"
                    },
                    {
                        type: "notes",
                        title: "Notes 用户画像与事件库",
                        subtitle: "跨会话用户偏好、工作习惯、重要约定与长期认知（当前平台 " + root.platformId + " 同类仅激活 1 个）"
                    }
                ]

                delegate: GlassCard {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    liveRefract: true
                    cornerRadius: 16
                    property string colType: modelData.type
                    property var colLibs: root.librariesOfType(colType)

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 10

                        RowLayout {
                            Layout.fillWidth: true
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                Text {
                                    text: modelData.title
                                    font.pixelSize: 14
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                                Text {
                                    text: modelData.subtitle
                                    font.pixelSize: 11
                                    color: Theme.textSecondary
                                    wrapMode: Text.Wrap
                                    Layout.fillWidth: true
                                }
                            }
                            SoftButton {
                                text: "+ 新建"
                                variant: "secondary"
                                fontSize: 11
                                onClicked: {
                                    newLibTypeSeg.currentId = colType
                                    newLibNameField.text = ""
                                    newLibDescField.text = ""
                                    createLibModal.open = true
                                }
                            }
                        }

                        ListView {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            spacing: 9
                            model: colLibs
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                            delegate: Rectangle {
                                id: libCard
                                width: ListView.view.width - 4
                                height: libCardCol.implicitHeight + 22
                                radius: 13
                                property bool isAct: root.isActiveForCurrentPlatform(modelData)
                                property bool isAllowed: root.isAllowedForCurrentPlatform(modelData)
                                color: cardMouse.containsMouse ? Theme.glassElevated : (isAct ? Theme.accentSoft : Theme.glassSubtle)
                                border.width: (isAct || cardMouse.containsMouse) ? 1.5 : 1
                                border.color: (isAct || cardMouse.containsMouse) ? Theme.accent : Theme.hairline
                                scale: cardMouse.pressed ? 0.975 : (cardMouse.containsMouse ? 1.01 : 1.0)
                                transformOrigin: Item.Center
                                Behavior on color { ColorAnimation { duration: 160; easing.type: Easing.OutCubic } }
                                Behavior on border.color { ColorAnimation { duration: 160; easing.type: Easing.OutCubic } }
                                Behavior on scale { NumberAnimation { duration: 130; easing.type: Easing.OutCubic } }

                                // Animated left active/hover accent bar
                                Rectangle {
                                    width: 3
                                    radius: 2
                                    anchors.left: parent.left
                                    anchors.leftMargin: 3
                                    anchors.verticalCenter: parent.verticalCenter
                                    height: (libCard.isAct || cardMouse.containsMouse) ? 28 : 0
                                    opacity: (libCard.isAct || cardMouse.containsMouse) ? 1.0 : 0.0
                                    color: Theme.accent
                                    Behavior on height { NumberAnimation { duration: 190; easing.type: Easing.OutCubic } }
                                    Behavior on opacity { NumberAnimation { duration: 160 } }
                                }

                                MouseArea {
                                    id: cardMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: root.openLibrary(modelData)
                                }

                                ColumnLayout {
                                    id: libCardCol
                                    anchors.fill: parent
                                    anchors.margins: 11
                                    spacing: 6

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8

                                        Text {
                                            text: modelData.name
                                            font.pixelSize: 14
                                            font.bold: true
                                            color: Theme.textPrimary
                                            Layout.fillWidth: true
                                            elide: Text.ElideRight
                                        }

                                        Rectangle {
                                            radius: 999
                                            implicitWidth: cntLbl.implicitWidth + 12
                                            implicitHeight: 20
                                            color: Theme.glassBg
                                            Text {
                                                id: cntLbl
                                                anchors.centerIn: parent
                                                text: modelData.record_count + " 条 · " + modelData.cluster_count + " 簇"
                                                font.pixelSize: 10
                                                color: Theme.textSecondary
                                            }
                                        }

                                        SoftSwitch {
                                            opacity: libCard.isAllowed ? 1.0 : 0.45
                                            checked: libCard.isAct
                                            onToggled: function(nextVal) {
                                                if (!libCard.isAllowed) {
                                                    root.toastRequested("warning", "当前平台「" + root.platformId + "」未获准访问此库，请先进入库详情 →「权限与权重」开启允许访问")
                                                    return
                                                }
                                                root.toggleActiveLibrary(modelData, nextVal)
                                            }
                                        }
                                    }

                                    Text {
                                        visible: (modelData.description || "").length > 0
                                        text: modelData.description || ""
                                        font.pixelSize: 11
                                        color: Theme.textSecondary
                                        wrapMode: Text.Wrap
                                        maximumLineCount: 2
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 6

                                        Repeater {
                                            model: modelData.bindings || []
                                            delegate: Rectangle {
                                                visible: modelData.is_allowed
                                                radius: 6
                                                implicitWidth: pChip.implicitWidth + 10
                                                implicitHeight: 18
                                                color: modelData.is_active ? Theme.successSoft : Theme.glassBg
                                                Text {
                                                    id: pChip
                                                    anchors.centerIn: parent
                                                    text: modelData.platform_id + (modelData.is_active ? " ●" : "")
                                                    font.pixelSize: 9
                                                    font.weight: modelData.is_active ? Font.DemiBold : Font.Normal
                                                    color: modelData.is_active ? Theme.success : Theme.textSecondary
                                                }
                                            }
                                        }

                                        Item { Layout.fillWidth: true }

                                        Row {
                                            spacing: 3
                                            Text {
                                                text: "点击进入详情"
                                                font.pixelSize: 10
                                                font.weight: Font.DemiBold
                                                color: Theme.accent
                                            }
                                            Text {
                                                text: "→"
                                                font.pixelSize: 11
                                                font.bold: true
                                                color: Theme.accent
                                                transform: Translate {
                                                    x: cardMouse.containsMouse ? 4 : 0
                                                    Behavior on x { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            ColumnLayout {
                                anchors.centerIn: parent
                                visible: colLibs.length === 0
                                spacing: 8
                                Text {
                                    Layout.alignment: Qt.AlignHCenter
                                    text: colType === "tips" ? "尚无 Tips 事实知识库" : "尚无 Notes 用户画像库"
                                    font.pixelSize: 12
                                    color: Theme.textMuted
                                }
                                SoftButton {
                                    Layout.alignment: Qt.AlignHCenter
                                    text: colType === "tips" ? "+ 创建首个 Tips 库" : "+ 创建首个 Notes 库"
                                    variant: "primary"
                                    fontSize: 11
                                    onClicked: {
                                        newLibTypeSeg.currentId = colType
                                        newLibNameField.text = colType === "tips" ? "默认环境事实库" : "默认用户画像库"
                                        newLibDescField.text = colType === "tips"
                                            ? "记录 SSH 主机、目录结构、已验证命令与关键路径"
                                            : "记录用户长期偏好、工作习惯与跨会话重要事项"
                                        createLibModal.open = true
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // ==================== LEVEL 2: SINGLE-LIBRARY WORKBENCH ====================
    ColumnLayout {
        id: workbenchPane
        anchors.fill: parent
        spacing: 10
        opacity: root.inDetailMode ? 1.0 : 0.0
        scale: root.inDetailMode ? 1.0 : 0.965
        visible: root.selectedLibrary !== null && opacity > 0.01
        enabled: root.inDetailMode
        transform: Translate {
            id: workbenchTranslate
            x: root.inDetailMode ? 0 : 30
            Behavior on x { NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }
        }
        Behavior on opacity { NumberAnimation { duration: 250; easing.type: Easing.OutCubic } }
        Behavior on scale { NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }

        // Top Breadcrumb & Library Action Bar
        GlassCard {
            Layout.fillWidth: true
            implicitHeight: 54
            elevated: true
            liveRefract: true
            cornerRadius: 15

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 10

                SoftButton {
                    text: "← 返回总览"
                    variant: "secondary"
                    fontSize: 11
                    onClicked: root.closeLibrary()
                }

                Rectangle {
                    radius: 999
                    implicitWidth: typePill.implicitWidth + 14
                    implicitHeight: 22
                    color: root.selectedLibrary && root.selectedLibrary.lib_type === "tips" ? Theme.accentSoft : Theme.successSoft
                    Text {
                        id: typePill
                        anchors.centerIn: parent
                        text: root.selectedLibrary && root.selectedLibrary.lib_type === "tips" ? "TIPS 事实库" : "NOTES 画像库"
                        font.pixelSize: 10
                        font.bold: true
                        color: root.selectedLibrary && root.selectedLibrary.lib_type === "tips" ? Theme.accent : Theme.success
                    }
                }

                Text {
                    text: root.selectedLibrary ? root.selectedLibrary.name : ""
                    font.pixelSize: 15
                    font.bold: true
                    color: Theme.textPrimary
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }

                SegmentedControl {
                    items: [
                        { id: "nodes", label: "节点与详情" },
                        { id: "playground", label: "检索测试台" },
                        { id: "clusters", label: "聚类可视化" },
                        { id: "permissions", label: "权限与权重" }
                    ]
                    currentId: root.detailTab
                    onSelected: function(id) {
                        root.switchDetailTab(id)
                    }
                }

                SoftButton {
                    text: "重建索引"
                    variant: "secondary"
                    fontSize: 11
                    onClicked: root.rebuildCurrentLibrary()
                }
                IconButton {
                    iconName: "upload"
                    tooltip: "导入 JSON"
                    variant: "secondary"
                    onClicked: root.importIntoCurrentLibrary()
                }
                IconButton {
                    iconName: "download"
                    tooltip: "导出 JSON"
                    variant: "secondary"
                    onClicked: root.exportCurrentLibrary()
                }
                IconButton {
                    iconName: "trash"
                    tooltip: "删除此知识库"
                    variant: "danger"
                    onClicked: {
                        if (!root.selectedLibrary) return
                        var libId = root.selectedLibrary.id
                        var libName = root.selectedLibrary.name
                        root.askConfirm(
                            "确认删除知识库",
                            "将永久删除「" + libName + "」及其全部节点、向量、修改历史和绑定配置，操作不可撤销。",
                            function() {
                                var res = Core.callCore("rag_delete_library", { "library_id": libId })
                                if (res.ok) {
                                    root.closeLibrary()
                                    toastRequested("info", "已删除知识库: " + libName)
                                } else if (res.error) {
                                    toastRequested("error", res.error.message)
                                }
                            }
                        )
                    }
                }
            }
        }

        // Level 2 Tab Stack
        StackLayout {
            id: detailTabStack
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: {
                if (root.detailTab === "nodes") return 0
                if (root.detailTab === "playground") return 1
                if (root.detailTab === "clusters") return 2
                return 3
            }
            transform: Translate { id: detailTabTranslate; y: 0 }

            ParallelAnimation {
                id: detailTabAnim
                NumberAnimation { target: detailTabStack; property: "opacity"; from: 0.25; to: 1.0; duration: 210; easing.type: Easing.OutCubic }
                NumberAnimation { target: detailTabStack; property: "scale"; from: 0.988; to: 1.0; duration: 220; easing.type: Easing.OutCubic }
                NumberAnimation { target: detailTabTranslate; property: "y"; from: 10; to: 0; duration: 220; easing.type: Easing.OutCubic }
            }

            // -------- TAB 0: PAGINATED NODE LIST + FULL NODE DETAIL & REVISIONS --------
            RowLayout {
                spacing: 12

                // Left: Paginated Node List
                GlassCard {
                    Layout.preferredWidth: 380
                    Layout.minimumWidth: 320
                    Layout.fillHeight: true
                    liveRefract: true
                    cornerRadius: 15

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            TextField {
                                id: nodeSearchField
                                Layout.fillWidth: true
                                placeholderText: "搜索内容 / subject / fact_key..."
                                color: Theme.textPrimary
                                placeholderTextColor: Theme.textMuted
                                background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                                onAccepted: {
                                    root.nodeSearch = text
                                    root.currentPage = 1
                                    root.refreshNodes()
                                }
                            }
                            SoftButton {
                                text: "+ 新增"
                                variant: "primary"
                                fontSize: 11
                                onClicked: {
                                    addContentArea.text = ""
                                    addSubjectField.text = ""
                                    addFactKeyField.text = ""
                                    addTagsField.text = ""
                                    addScopeField.text = "global"
                                    addNodeModal.open = true
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            SegmentedControl {
                                fontSize: 10
                                itemHeight: 22
                                itemPadding: 7
                                items: [
                                    { id: "active", label: "活跃" },
                                    { id: "superseded", label: "已替代" },
                                    { id: "all", label: "全部" }
                                ]
                                currentId: root.nodeStatusFilter
                                onSelected: function(id) {
                                    root.nodeStatusFilter = id
                                    root.currentPage = 1
                                    root.refreshNodes()
                                }
                            }
                            Item { Layout.fillWidth: true }
                            SegmentedControl {
                                fontSize: 10
                                itemHeight: 22
                                itemPadding: 6
                                items: [
                                    { id: "20", label: "20" },
                                    { id: "50", label: "50" },
                                    { id: "100", label: "100" }
                                ]
                                currentId: String(root.pageSize)
                                onSelected: function(id) {
                                    root.pageSize = Number(id)
                                    root.currentPage = 1
                                    root.refreshNodes()
                                }
                            }
                        }

                        ListView {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            spacing: 6
                            model: root.nodesList
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                            delegate: Rectangle {
                                id: nodeRowDelegate
                                width: ListView.view.width - 4
                                height: nCol.implicitHeight + 16
                                radius: 10
                                property bool isSel: root.selectedNodeDetail && root.selectedNodeDetail.id === modelData.id
                                color: isSel ? Theme.accentSoft : (nMouse.containsMouse ? Theme.glassElevated : Theme.glassSubtle)
                                border.width: isSel ? 1.5 : 1
                                border.color: isSel ? Theme.accent : (nMouse.containsMouse ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.4) : Theme.hairline)
                                scale: nMouse.pressed ? 0.985 : 1.0
                                Behavior on color { ColorAnimation { duration: 140 } }
                                Behavior on border.color { ColorAnimation { duration: 150 } }
                                Behavior on scale { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }

                                Rectangle {
                                    width: 3
                                    radius: 2
                                    anchors.left: parent.left
                                    anchors.leftMargin: 3
                                    anchors.verticalCenter: parent.verticalCenter
                                    height: nodeRowDelegate.isSel ? 22 : 0
                                    opacity: nodeRowDelegate.isSel ? 1.0 : 0.0
                                    color: Theme.accent
                                    Behavior on height { NumberAnimation { duration: 170; easing.type: Easing.OutCubic } }
                                    Behavior on opacity { NumberAnimation { duration: 140 } }
                                }

                                MouseArea {
                                    id: nMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: root.loadNodeDetail(modelData.id, false)
                                }

                                ColumnLayout {
                                    id: nCol
                                    anchors.fill: parent
                                    anchors.margins: 8
                                    spacing: 4

                                    Text {
                                        text: modelData.summary || ""
                                        font.pixelSize: 12
                                        font.weight: Font.Medium
                                        color: Theme.textPrimary
                                        wrapMode: Text.Wrap
                                        maximumLineCount: 2
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 5
                                        Text {
                                            text: "#" + modelData.id + " · " + root.formatTs(modelData.created_at)
                                            font.pixelSize: 10
                                            color: Theme.textMuted
                                        }
                                        Rectangle {
                                            radius: 5
                                            implicitWidth: pLbl.implicitWidth + 8
                                            implicitHeight: 16
                                            color: Theme.glassBg
                                            Text {
                                                id: pLbl
                                                anchors.centerIn: parent
                                                text: modelData.created_by_platform || "unknown"
                                                font.pixelSize: 9
                                                color: Theme.textSecondary
                                            }
                                        }
                                        Item { Layout.fillWidth: true }
                                        Text {
                                            text: "命中 " + (modelData.hit_count || 0)
                                            font.pixelSize: 10
                                            color: Theme.textSecondary
                                        }
                                        Rectangle {
                                            radius: 999
                                            implicitWidth: effTxt.implicitWidth + 10
                                            implicitHeight: 17
                                            color: root.effectivenessBg(modelData.effectiveness_pct)
                                            Text {
                                                id: effTxt
                                                anchors.centerIn: parent
                                                text: "有效 " + root.effectivenessText(modelData.effectiveness_pct)
                                                font.pixelSize: 9
                                                font.bold: true
                                                color: root.effectivenessColor(modelData.effectiveness_pct)
                                            }
                                        }
                                    }
                                }
                            }

                            Text {
                                anchors.centerIn: parent
                                visible: root.nodesList.length === 0
                                text: "暂无匹配节点，点击右上角「+ 新增」或由 Agent 写入"
                                font.pixelSize: 12
                                color: Theme.textMuted
                            }
                        }

                        // Pagination Footer
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            property int totalPages: Math.max(1, Math.ceil(root.nodesTotal / Math.max(1, root.pageSize)))
                            SoftButton {
                                text: "上一页"
                                variant: "secondary"
                                fontSize: 10
                                enabled: root.currentPage > 1
                                onClicked: { root.currentPage -= 1; root.refreshNodes() }
                            }
                            Text {
                                Layout.fillWidth: true
                                horizontalAlignment: Text.AlignHCenter
                                text: "第 " + root.currentPage + " / " + parent.totalPages + " 页 · 共 " + root.nodesTotal + " 条"
                                font.pixelSize: 11
                                color: Theme.textSecondary
                            }
                            SoftButton {
                                text: "下一页"
                                variant: "secondary"
                                fontSize: 10
                                enabled: root.currentPage < parent.totalPages
                                onClicked: { root.currentPage += 1; root.refreshNodes() }
                            }
                        }
                    }
                }

                // Right: Full Node Detail & Revision History Panel
                GlassCard {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    liveRefract: true
                    cornerRadius: 15

                    Text {
                        anchors.centerIn: parent
                        visible: root.selectedNodeDetail === null
                        text: "在左侧点击任意节点查看完整元数据、有效性统计与修改历史"
                        font.pixelSize: 12
                        color: Theme.textMuted
                    }

                    ScrollView {
                        id: nodeDetailScroll
                        anchors.fill: parent
                        anchors.margins: 14
                        visible: root.selectedNodeDetail !== null
                        clip: true
                        contentWidth: availableWidth
                        transform: Translate { id: nodeDetailTranslate; y: 0 }

                        ParallelAnimation {
                            id: nodeDetailAnim
                            NumberAnimation { target: nodeDetailScroll; property: "opacity"; from: 0.25; to: 1.0; duration: 190; easing.type: Easing.OutCubic }
                            NumberAnimation { target: nodeDetailTranslate; property: "y"; from: 8; to: 0; duration: 190; easing.type: Easing.OutCubic }
                        }

                        ColumnLayout {
                            width: parent.width
                            spacing: 12

                            // Header Actions
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                Text {
                                    text: root.selectedNodeDetail ? ("节点 #" + root.selectedNodeDetail.id) : ""
                                    font.pixelSize: 16
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                                Rectangle {
                                    radius: 999
                                    implicitWidth: stBadge.implicitWidth + 12
                                    implicitHeight: 20
                                    color: root.selectedNodeDetail && root.selectedNodeDetail.status === "active" ? Theme.successSoft : Theme.warningSoft
                                    Text {
                                        id: stBadge
                                        anchors.centerIn: parent
                                        text: root.selectedNodeDetail ? (root.selectedNodeDetail.status || "") : ""
                                        font.pixelSize: 10
                                        font.bold: true
                                        color: root.selectedNodeDetail && root.selectedNodeDetail.status === "active" ? Theme.success : Theme.warning
                                    }
                                }
                                Item { Layout.fillWidth: true }
                                SoftButton {
                                    visible: !root.editingNode
                                    text: "编辑节点"
                                    variant: "primary"
                                    fontSize: 11
                                    onClicked: root.beginEditNode()
                                }
                                SoftButton {
                                    visible: root.editingNode
                                    text: "保存修改"
                                    variant: "primary"
                                    fontSize: 11
                                    onClicked: root.saveEditedNode()
                                }
                                SoftButton {
                                    visible: root.editingNode
                                    text: "取消"
                                    variant: "secondary"
                                    fontSize: 11
                                    onClicked: root.editingNode = false
                                }
                                SoftButton {
                                    text: "删除节点"
                                    variant: "danger"
                                    fontSize: 11
                                    onClicked: {
                                        if (!root.selectedNodeDetail || !root.selectedLibrary) return
                                        var nid = root.selectedNodeDetail.id
                                        var lid = root.selectedLibrary.id
                                        root.askConfirm(
                                            "确认删除节点 #" + nid,
                                            "删除后该节点将不再参与检索，并从本库中移除。是否继续？",
                                            function() {
                                                var res = Core.callCore("rag_delete_node", { "library_id": lid, "id": nid, "hard": true })
                                                if (res.ok) {
                                                    root.selectedNodeDetail = null
                                                    toastRequested("info", "已删除节点 #" + nid)
                                                    root.refreshNodes()
                                                    root.refreshOverview()
                                                } else if (res.error) {
                                                    toastRequested("error", res.error.message)
                                                }
                                            }
                                        )
                                    }
                                }
                            }

                            // Content View OR Inline Edit Form
                            Rectangle {
                                visible: !root.editingNode
                                Layout.fillWidth: true
                                implicitHeight: contentReadTxt.implicitHeight + 20
                                radius: 11
                                color: Theme.glassSubtle
                                border.width: 1
                                border.color: Theme.hairline
                                Text {
                                    id: contentReadTxt
                                    anchors.fill: parent
                                    anchors.margins: 10
                                    text: root.selectedNodeDetail ? (root.selectedNodeDetail.content || "") : ""
                                    font.pixelSize: 13
                                    color: Theme.textPrimary
                                    wrapMode: Text.Wrap
                                }
                            }

                            ColumnLayout {
                                visible: root.editingNode
                                Layout.fillWidth: true
                                spacing: 7
                                TextArea {
                                    id: editContentArea
                                    Layout.fillWidth: true
                                    implicitHeight: 90
                                    wrapMode: TextArea.Wrap
                                    color: Theme.textPrimary
                                    background: Rectangle { radius: 9; color: Theme.glassSubtle; border.width: 1; border.color: Theme.accent }
                                }
                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    TextField { id: editSubjectField; Layout.fillWidth: true; placeholderText: "Subject"; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                                    TextField { id: editFactKeyField; Layout.fillWidth: true; placeholderText: "fact_key (如 infra:ssh:host)"; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                                    TextField { id: editScopeField; Layout.preferredWidth: 110; placeholderText: "scope"; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                                }
                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    TextField { id: editTagsField; Layout.fillWidth: true; placeholderText: "tags (逗号分隔)"; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                                    TextField { id: editEntitiesField; Layout.fillWidth: true; placeholderText: "entities (逗号分隔)"; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                                    TextField { id: editWeightField; Layout.preferredWidth: 70; placeholderText: "权重"; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                                }
                                TextField {
                                    id: editNoteField
                                    Layout.fillWidth: true
                                    placeholderText: "本次修改说明（将记入修改历史）"
                                    color: Theme.textPrimary
                                    background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                                }
                            }

                            // Human-Only Telemetry & Audit Provenance Card
                            Rectangle {
                                Layout.fillWidth: true
                                implicitHeight: metaGridCol.implicitHeight + 18
                                radius: 11
                                color: Theme.glassSubtle
                                border.width: 1
                                border.color: Theme.hairline

                                ColumnLayout {
                                    id: metaGridCol
                                    anchors.fill: parent
                                    anchors.margins: 9
                                    spacing: 8

                                    // Effectiveness Progress Strip (Human-only, hidden from Agent)
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 10
                                        Text {
                                            text: "有效性（仅人工可见）"
                                            font.pixelSize: 11
                                            font.bold: true
                                            color: Theme.textSecondary
                                        }
                                        Rectangle {
                                            Layout.fillWidth: true
                                            height: 7
                                            radius: 3.5
                                            color: Theme.hairline
                                            Rectangle {
                                                height: parent.height
                                                radius: 3.5
                                                color: root.selectedNodeDetail ? root.effectivenessColor(root.selectedNodeDetail.effectiveness_pct) : Theme.accent
                                                width: parent.width * Math.min(1.0, Math.max(0.0, Number((root.selectedNodeDetail && root.selectedNodeDetail.effectiveness_pct) || 0) / 100.0))
                                                Behavior on width { NumberAnimation { duration: 360; easing.type: Easing.OutCubic } }
                                                Behavior on color { ColorAnimation { duration: 240 } }
                                            }
                                        }
                                        Text {
                                            text: root.selectedNodeDetail
                                                ? ("有效反馈 " + root.selectedNodeDetail.hit_count + " / 命中召回 " + root.selectedNodeDetail.recall_count
                                                   + " (" + root.effectivenessText(root.selectedNodeDetail.effectiveness_pct) + ")")
                                                : ""
                                            font.pixelSize: 11
                                            font.bold: true
                                            color: root.selectedNodeDetail ? root.effectivenessColor(root.selectedNodeDetail.effectiveness_pct) : Theme.textPrimary
                                        }
                                    }

                                    GridLayout {
                                        Layout.fillWidth: true
                                        columns: 2
                                        rowSpacing: 4
                                        columnSpacing: 16
                                        Text { text: "创建平台: " + ((root.selectedNodeDetail && root.selectedNodeDetail.created_by_platform) || "—"); font.pixelSize: 11; color: Theme.textSecondary }
                                        Text { text: "最后修改平台: " + ((root.selectedNodeDetail && root.selectedNodeDetail.updated_by_platform) || "—"); font.pixelSize: 11; color: Theme.textSecondary }
                                        Text { text: "创建时间: " + root.formatTs(root.selectedNodeDetail && root.selectedNodeDetail.created_at); font.pixelSize: 11; color: Theme.textSecondary }
                                        Text { text: "最后修改: " + root.formatTs(root.selectedNodeDetail && root.selectedNodeDetail.updated_at); font.pixelSize: 11; color: Theme.textSecondary }
                                        Text { text: "Subject / Scope: " + ((root.selectedNodeDetail && root.selectedNodeDetail.subject) || "—") + " · " + ((root.selectedNodeDetail && root.selectedNodeDetail.scope) || "global"); font.pixelSize: 11; color: Theme.textSecondary }
                                        Text { text: "Fact Key / 权重: " + ((root.selectedNodeDetail && root.selectedNodeDetail.fact_key) || "—") + " · w=" + ((root.selectedNodeDetail && root.selectedNodeDetail.weight) || 1.0); font.pixelSize: 11; color: Theme.textSecondary }
                                    }
                                }
                            }

                            // 1-Hop Neighbors
                            ColumnLayout {
                                visible: !!(root.selectedNodeDetail && root.selectedNodeDetail.neighbors && root.selectedNodeDetail.neighbors.length > 0)
                                Layout.fillWidth: true
                                spacing: 5
                                Text { text: "一跳联想邻居（点击跳转）"; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
                                Flow {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    Repeater {
                                        model: (root.selectedNodeDetail && root.selectedNodeDetail.neighbors) || []
                                        delegate: Rectangle {
                                            radius: 8
                                            implicitWidth: Math.min(260, nbTxt.implicitWidth + 14)
                                            implicitHeight: 24
                                            color: Theme.accentSoft
                                            Text {
                                                id: nbTxt
                                                anchors.centerIn: parent
                                                width: Math.min(implicitWidth, 246)
                                                text: "#" + modelData.id + " (" + Number(modelData.weight).toFixed(2) + ") " + modelData.summary
                                                font.pixelSize: 10
                                                color: Theme.accent
                                                elide: Text.ElideRight
                                            }
                                            MouseArea {
                                                anchors.fill: parent
                                                cursorShape: Qt.PointingHandCursor
                                                onClicked: root.loadNodeDetail(modelData.id, false)
                                            }
                                        }
                                    }
                                }
                            }

                            // Revision History Timeline (Human-Only + Delete Single / Clear All)
                            RowLayout {
                                Layout.fillWidth: true
                                Text {
                                    text: "修改历史记录 (" + ((root.selectedNodeDetail && root.selectedNodeDetail.revisions) ? root.selectedNodeDetail.revisions.length : 0) + ")"
                                    font.pixelSize: 12
                                    font.bold: true
                                    color: Theme.textPrimary
                                    Layout.fillWidth: true
                                }
                                SoftButton {
                                    visible: !!(root.selectedNodeDetail && root.selectedNodeDetail.revisions && root.selectedNodeDetail.revisions.length > 0)
                                    text: "清空修改历史"
                                    variant: "secondary"
                                    fontSize: 10
                                    onClicked: {
                                        var lid = root.selectedLibrary.id
                                        var mid = root.selectedNodeDetail.id
                                        root.askConfirm(
                                            "清空修改历史",
                                            "确认清空节点 #" + mid + " 的全部修改历史记录？（不影响当前节点内容）",
                                            function() {
                                                var res = Core.callCore("rag_clear_revisions", { "library_id": lid, "mem_id": mid })
                                                if (res.ok) {
                                                    toastRequested("info", "已清空修改历史")
                                                    root.loadNodeDetail(mid, false)
                                                }
                                            }
                                        )
                                    }
                                }
                            }

                            Repeater {
                                model: (root.selectedNodeDetail && root.selectedNodeDetail.revisions) || []
                                delegate: Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: revCol.implicitHeight + 14
                                    radius: 9
                                    color: Theme.glassSubtle
                                    border.width: 1
                                    border.color: Theme.hairline
                                    ColumnLayout {
                                        id: revCol
                                        anchors.fill: parent
                                        anchors.margins: 7
                                        spacing: 4
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            Text {
                                                text: "Rev #" + modelData.rev_no + " · " + modelData.change_type + " · by " + modelData.editor_platform + " · " + root.formatTs(modelData.edited_at)
                                                font.pixelSize: 10
                                                font.bold: true
                                                color: Theme.accent
                                                Layout.fillWidth: true
                                            }
                                            SoftButton {
                                                text: "删除记录"
                                                variant: "ghost"
                                                fontSize: 10
                                                onClicked: {
                                                    var lid = root.selectedLibrary.id
                                                    var mid = root.selectedNodeDetail.id
                                                    var rid = modelData.rev_id
                                                    var res = Core.callCore("rag_delete_revision", { "library_id": lid, "rev_id": rid })
                                                    if (res.ok) {
                                                        toastRequested("info", "已删除修订记录 #" + modelData.rev_no)
                                                        root.loadNodeDetail(mid, false)
                                                    }
                                                }
                                            }
                                        }
                                        Text {
                                            visible: (modelData.change_note || "").length > 0
                                            text: "备注: " + modelData.change_note
                                            font.pixelSize: 10
                                            color: Theme.textSecondary
                                        }
                                        Text {
                                            text: "旧: " + (modelData.prev_content || "")
                                            font.pixelSize: 10
                                            color: Theme.danger
                                            wrapMode: Text.Wrap
                                            Layout.fillWidth: true
                                        }
                                        Text {
                                            text: "新: " + (modelData.new_content || "")
                                            font.pixelSize: 10
                                            color: Theme.success
                                            wrapMode: Text.Wrap
                                            Layout.fillWidth: true
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // -------- TAB 1: RETRIEVAL PLAYGROUND --------
            ColumnLayout {
                spacing: 10

                GlassCard {
                    Layout.fillWidth: true
                    implicitHeight: pgBarCol.implicitHeight + 20
                    liveRefract: true
                    cornerRadius: 15
                    ColumnLayout {
                        id: pgBarCol
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            TextField {
                                id: pgQueryField
                                Layout.fillWidth: true
                                placeholderText: "输入检索语句测试混合打分 / 硬匹配（例如：连接 10.0.10.21 的 SSH 密钥在哪）"
                                color: Theme.textPrimary
                                placeholderTextColor: Theme.textMuted
                                background: Rectangle { radius: 9; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                                onAccepted: root.runPlaygroundQuery()
                            }
                            SoftButton {
                                text: "执行检索"
                                variant: "primary"
                                onClicked: root.runPlaygroundQuery()
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            SegmentedControl {
                                fontSize: 10; itemHeight: 22
                                items: [
                                    { id: "hybrid", label: "混合检索" },
                                    { id: "hard_match", label: "硬匹配" }
                                ]
                                currentId: root.pgMode
                                onSelected: function(id) { root.pgMode = id }
                            }
                            SegmentedControl {
                                visible: root.pgMode === "hard_match"
                                fontSize: 10; itemHeight: 22
                                items: [
                                    { id: "contains", label: "包含" },
                                    { id: "exact", label: "精确" },
                                    { id: "prefix", label: "前缀" },
                                    { id: "regex", label: "正则" }
                                ]
                                currentId: root.pgMatchType
                                onSelected: function(id) { root.pgMatchType = id }
                            }
                            SegmentedControl {
                                visible: root.pgMode === "hybrid"
                                fontSize: 10; itemHeight: 22
                                items: [
                                    { id: "auto", label: "Rerank 自动" },
                                    { id: "on", label: "强制开" },
                                    { id: "off", label: "关闭" }
                                ]
                                currentId: root.pgRerank
                                onSelected: function(id) { root.pgRerank = id }
                            }
                            RowLayout {
                                spacing: 4
                                Text { text: "1-hop 联想"; font.pixelSize: 11; color: Theme.textSecondary }
                                SoftSwitch {
                                    checked: root.pgIncludeAssoc
                                    onToggled: function(v) { root.pgIncludeAssoc = v }
                                }
                            }
                            Item { Layout.fillWidth: true }
                            SoftButton {
                                visible: root.queryResult !== null
                                text: "在聚类图中高亮本次检索"
                                variant: "secondary"
                                fontSize: 10
                                onClicked: {
                                    root.visIncludeLastQuery = true
                                    root.switchDetailTab("clusters")
                                }
                            }
                        }

                        // Latency & Telemetry Strip
                        Rectangle {
                            visible: !!(root.queryResult && root.queryResult.timing)
                            Layout.fillWidth: true
                            implicitHeight: 30
                            radius: 8
                            color: Theme.accentSoft
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 10
                                spacing: 12
                                property var t: (root.queryResult && root.queryResult.timing) || ({})
                                Text { text: "总耗时 " + Number(parent.t.total_ms || 0).toFixed(2) + " ms"; font.pixelSize: 11; font.bold: true; color: Theme.accent }
                                Text { text: "向量 " + Number(parent.t.embedding_ms || 0).toFixed(2) + " ms" + (parent.t.embedding_cache_hit ? " (LRU)" : ""); font.pixelSize: 10; color: Theme.textPrimary }
                                Text { text: "召回 " + Number(parent.t.retrieval_ms || 0).toFixed(2) + " ms"; font.pixelSize: 10; color: Theme.textPrimary }
                                Text { text: "精排 " + (parent.t.rerank_skipped ? "已跳过" : (Number(parent.t.rerank_ms || 0).toFixed(2) + " ms")); font.pixelSize: 10; color: Theme.textPrimary }
                                Text { text: "扫描 " + (parent.t.scanned_rows || 0) + " 行 · 阈值 τ=" + (parent.t.threshold !== null && parent.t.threshold !== undefined ? Number(parent.t.threshold).toFixed(2) : "—"); font.pixelSize: 10; color: Theme.textSecondary }
                                Item { Layout.fillWidth: true }
                                Text { text: "命中 " + ((root.queryResult && root.queryResult.hits) ? root.queryResult.hits.length : 0) + " 条"; font.pixelSize: 11; font.bold: true; color: Theme.success }
                            }
                        }
                    }
                }

                GlassCard {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    liveRefract: true
                    cornerRadius: 15

                    ListView {
                        id: pgResultList
                        anchors.fill: parent
                        anchors.margins: 10
                        clip: true
                        spacing: 8
                        model: (root.queryResult && root.queryResult.hits) || []
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                        transform: Translate { id: pgResultTranslate; y: 0 }

                        ParallelAnimation {
                            id: pgResultAnim
                            NumberAnimation { target: pgResultList; property: "opacity"; from: 0.2; to: 1.0; duration: 220; easing.type: Easing.OutCubic }
                            NumberAnimation { target: pgResultTranslate; property: "y"; from: 12; to: 0; duration: 230; easing.type: Easing.OutCubic }
                        }

                        delegate: Rectangle {
                            width: ListView.view.width - 6
                            height: hitCol.implicitHeight + 18
                            radius: 11
                            color: hitHover.containsMouse ? Theme.glassElevated : Theme.glassSubtle
                            border.width: 1
                            border.color: hitHover.containsMouse ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45) : Theme.hairline
                            Behavior on color { ColorAnimation { duration: 140 } }
                            Behavior on border.color { ColorAnimation { duration: 150 } }

                            MouseArea {
                                id: hitHover
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.NoButton
                            }

                            ColumnLayout {
                                id: hitCol
                                anchors.fill: parent
                                anchors.margins: 9
                                spacing: 6

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 8
                                    Text { text: "#" + (index + 1) + " · ID " + modelData.id; font.pixelSize: 11; font.bold: true; color: Theme.accent }
                                    Rectangle {
                                        radius: 999
                                        implicitWidth: scTxt.implicitWidth + 12
                                        implicitHeight: 19
                                        color: Theme.successSoft
                                        Text { id: scTxt; anchors.centerIn: parent; text: "综合分 " + Number(modelData.score || 0).toFixed(3); font.pixelSize: 10; font.bold: true; color: Theme.success }
                                    }
                                    Rectangle {
                                        visible: !!(modelData.breakdown && modelData.breakdown.exact_key_floor_applied)
                                        radius: 999
                                        implicitWidth: ekTxt.implicitWidth + 10
                                        implicitHeight: 19
                                        color: Theme.warningSoft
                                        Text { id: ekTxt; anchors.centerIn: parent; text: "精确键底线保护"; font.pixelSize: 10; font.bold: true; color: Theme.warning }
                                    }
                                    Item { Layout.fillWidth: true }
                                    SoftButton {
                                        text: "查看节点详情"
                                        variant: "ghost"
                                        fontSize: 10
                                        onClicked: root.loadNodeDetail(modelData.id, true)
                                    }
                                }

                                Text {
                                    text: modelData.content || ""
                                    font.pixelSize: 12
                                    color: Theme.textPrimary
                                    wrapMode: Text.Wrap
                                    Layout.fillWidth: true
                                }

                                // 6-Dim Score Breakdown Bar
                                RowLayout {
                                    visible: !!modelData.breakdown
                                    Layout.fillWidth: true
                                    spacing: 6
                                    property var bd: modelData.breakdown || ({})
                                    Text {
                                        text: "E:" + (parent.bd.rerank !== null && parent.bd.rerank !== undefined ? Number(parent.bd.rerank).toFixed(2) : "—")
                                            + " · D:" + Number(parent.bd.dense || 0).toFixed(2)
                                            + " · B:" + Number(parent.bd.bm25 || 0).toFixed(2)
                                            + " · T:" + Number(parent.bd.recency || 0).toFixed(2)
                                            + " · F:" + Number(parent.bd.feedback || 0).toFixed(2)
                                            + " · M:" + Number(parent.bd.weight || 0).toFixed(2)
                                        font.pixelSize: 10
                                        font.family: "Consolas"
                                        color: Theme.textSecondary
                                    }
                                    Item { Layout.fillWidth: true }
                                    Row {
                                        spacing: 2
                                        Rectangle { width: Math.max(4, Number((modelData.breakdown && modelData.breakdown.dense) || 0) * 44); height: 6; radius: 3; color: "#3B82F6" }
                                        Rectangle { width: Math.max(4, Number((modelData.breakdown && modelData.breakdown.bm25) || 0) * 44); height: 6; radius: 3; color: "#10B981" }
                                        Rectangle { width: Math.max(4, Number((modelData.breakdown && modelData.breakdown.recency) || 0) * 24); height: 6; radius: 3; color: "#F59E0B" }
                                        Rectangle { width: Math.max(4, Number((modelData.breakdown && modelData.breakdown.feedback) || 0) * 24); height: 6; radius: 3; color: "#EC4899" }
                                    }
                                }
                            }
                        }

                        Text {
                            anchors.centerIn: parent
                            visible: !root.queryResult || !root.queryResult.hits || root.queryResult.hits.length === 0
                            text: root.queryResult ? "未命中符合阈值的记录，可尝试切换「硬匹配」或调整检索词" : "输入测试语句并点击「执行检索」即可查看耗时、6 维打分拆解与一跳联想"
                            font.pixelSize: 12
                            color: Theme.textMuted
                        }
                    }
                }
            }

            // -------- TAB 2: 2D PCA CLUSTER VISUALIZATION --------
            GlassCard {
                liveRefract: true
                cornerRadius: 15
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 8

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10
                        Text {
                            text: "2D PCA 向量聚类与一跳联想分布图（滚轮缩放 / 拖拽平移 / 点击节点跳转详情）"
                            font.pixelSize: 12
                            font.bold: true
                            color: Theme.textPrimary
                            Layout.fillWidth: true
                        }
                        RowLayout {
                            spacing: 5
                            Text { text: "叠加最近检索"; font.pixelSize: 11; color: Theme.textSecondary }
                            SoftSwitch {
                                checked: root.visIncludeLastQuery
                                onToggled: function(v) {
                                    root.visIncludeLastQuery = v
                                    root.refreshClusterVis()
                                }
                            }
                        }
                        SoftButton {
                            text: "刷新投影"
                            variant: "secondary"
                            fontSize: 11
                            onClicked: root.refreshClusterVis()
                        }
                    }

                    RagClusterCanvas {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        visData: root.clusterVisData
                        onNodeClicked: function(nodeId) {
                            root.loadNodeDetail(nodeId, true)
                        }
                    }
                }
            }

            // -------- TAB 3: PLATFORM ACCESS, PERMISSIONS & SCORING WEIGHTS --------
            ScrollView {
                clip: true
                contentWidth: availableWidth
                ColumnLayout {
                    width: parent.width
                    spacing: 12

                    // Platform Permissions Matrix
                    GlassCard {
                        Layout.fillWidth: true
                        implicitHeight: permCol.implicitHeight + 24
                        liveRefract: true
                        cornerRadius: 15
                        ColumnLayout {
                            id: permCol
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 8

                            Text { text: "平台访问与细粒度权限矩阵"; font.pixelSize: 14; font.bold: true; color: Theme.textPrimary }
                            Text { text: "可独立配置各智能体平台是否允许访问、是否设为当前激活库，以及只读/仅新增/无批量/全权与单比特权限。"; font.pixelSize: 11; color: Theme.textSecondary }

                            Repeater {
                                model: ["antigravity", "codex", "dsh"]
                                delegate: Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: bRowCol.implicitHeight + 16
                                    radius: 10
                                    color: Theme.glassSubtle
                                    border.width: 1
                                    border.color: Theme.hairline
                                    property string pid: modelData
                                    property var bObj: root.bindingFor(root.selectedLibrary, pid)
                                    property bool allowed: !!(bObj && bObj.is_allowed)
                                    property bool active: !!(bObj && bObj.is_active)
                                    property int mask: bObj ? Number(bObj.perm_mask || 0) : 127

                                    ColumnLayout {
                                        id: bRowCol
                                        anchors.fill: parent
                                        anchors.margins: 8
                                        spacing: 6

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 10
                                            Text { text: pid.toUpperCase(); font.pixelSize: 12; font.bold: true; color: Theme.textPrimary; Layout.preferredWidth: 100 }
                                            Text { text: "允许访问"; font.pixelSize: 11; color: Theme.textSecondary }
                                            SoftSwitch {
                                                checked: allowed
                                                onToggled: function(v) { root.updatePlatformBinding(pid, v, v && active, mask) }
                                            }
                                            Text { text: "激活中"; font.pixelSize: 11; color: Theme.textSecondary }
                                            SoftSwitch {
                                                enabled: allowed
                                                checked: active
                                                onToggled: function(v) { root.updatePlatformBinding(pid, allowed, v, mask) }
                                            }
                                            Item { Layout.fillWidth: true }
                                            Repeater {
                                                model: [
                                                    { label: "只读", val: 3 },
                                                    { label: "仅新增", val: 7 },
                                                    { label: "无批量", val: 31 },
                                                    { label: "全权", val: 127 }
                                                ]
                                                delegate: SoftButton {
                                                    text: modelData.label
                                                    variant: mask === modelData.val ? "primary" : "secondary"
                                                    fontSize: 10
                                                    horizontalPadding: 8
                                                    verticalPadding: 2
                                                    onClicked: root.updatePlatformBinding(pid, true, active, modelData.val)
                                                }
                                            }
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            Repeater {
                                                model: [
                                                    { bit: 1, label: "读取" },
                                                    { bit: 2, label: "硬匹配" },
                                                    { bit: 4, label: "新增" },
                                                    { bit: 8, label: "修改" },
                                                    { bit: 16, label: "删除" },
                                                    { bit: 32, label: "批量写" },
                                                    { bit: 64, label: "导出" }
                                                ]
                                                delegate: Rectangle {
                                                    property bool on: (mask & modelData.bit) !== 0
                                                    radius: 6
                                                    implicitWidth: bitTxt.implicitWidth + 12
                                                    implicitHeight: 20
                                                    color: on ? Theme.accentSoft : Theme.glassBg
                                                    border.width: 1
                                                    border.color: on ? Theme.accent : Theme.hairline
                                                    scale: bitMouse.pressed ? 0.94 : 1.0
                                                    Behavior on color { ColorAnimation { duration: 150 } }
                                                    Behavior on border.color { ColorAnimation { duration: 150 } }
                                                    Behavior on scale { NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }
                                                    Text {
                                                        id: bitTxt
                                                        anchors.centerIn: parent
                                                        text: modelData.label
                                                        font.pixelSize: 10
                                                        color: on ? Theme.accent : Theme.textMuted
                                                    }
                                                    MouseArea {
                                                        id: bitMouse
                                                        anchors.fill: parent
                                                        cursorShape: Qt.PointingHandCursor
                                                        onClicked: {
                                                            var nextMask = on ? (mask & ~modelData.bit) : (mask | modelData.bit)
                                                            root.updatePlatformBinding(pid, allowed, active, nextMask)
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

                    // Library Metadata & 6-Dim Hybrid Scoring Weights
                    GlassCard {
                        Layout.fillWidth: true
                        implicitHeight: scoreCol.implicitHeight + 24
                        liveRefract: true
                        cornerRadius: 15
                        ColumnLayout {
                            id: scoreCol
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 10

                            Text { text: "库元数据与 6 维混合打分权重"; font.pixelSize: 14; font.bold: true; color: Theme.textPrimary }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                TextField { id: libMetaNameField; Layout.preferredWidth: 220; placeholderText: "知识库名称"; color: Theme.textPrimary; background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                                TextField { id: libMetaDescField; Layout.fillWidth: true; placeholderText: "知识库描述"; color: Theme.textPrimary; background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                            }

                            GridLayout {
                                Layout.fillWidth: true
                                columns: 4
                                columnSpacing: 10
                                rowSpacing: 8

                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "w_rerank (精排)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: wRerankField; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "w_dense (语义)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: wDenseField; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "w_bm25 (词汇)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: wBm25Field; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "w_recency (时效)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: wRecencyField; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "w_feedback (反馈)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: wFeedbackField; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "w_manual (权重)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: wManualField; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "半衰期 (天)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: halfLifeField; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                                ColumnLayout { Layout.fillWidth: true; spacing: 2; Text { text: "精确键底线 (P)"; font.pixelSize: 10; color: Theme.textSecondary } TextField { id: exactFloorField; Layout.fillWidth: true; color: Theme.textPrimary; background: Rectangle { radius: 7; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } } }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                Item { Layout.fillWidth: true }
                                SoftButton {
                                    text: "恢复默认权重"
                                    variant: "secondary"
                                    onClicked: root.saveLibraryMetaAndScoring(true)
                                }
                                SoftButton {
                                    text: "保存配置"
                                    variant: "primary"
                                    onClicked: root.saveLibraryMetaAndScoring(false)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // ==================== MODALS ====================
    RagSecurityModal {
        id: securityModal
        blurSourceItem: root.blurSourceItem
        onSettingsSaved: root.refreshOverview()
        onToastRequested: function(kind, text) { root.toastRequested(kind, text) }
    }

    FrostedModal {
        id: createLibModal
        blurSourceItem: root.blurSourceItem
        modalWidth: 480
        modalHeight: 330
        onDismissRequested: createLibModal.open = false

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 12

            Text { text: "新建 RAG 知识库"; font.pixelSize: 16; font.bold: true; color: Theme.textPrimary }

            SegmentedControl {
                id: newLibTypeSeg
                items: [
                    { id: "tips", label: "Tips 事实与路径库" },
                    { id: "notes", label: "Notes 用户画像与事件库" }
                ]
                currentId: "tips"
                onSelected: function(id) { currentId = id }
            }

            TextField {
                id: newLibNameField
                Layout.fillWidth: true
                placeholderText: "知识库名称（必填）"
                color: Theme.textPrimary
                placeholderTextColor: Theme.textMuted
                background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
            }

            TextArea {
                id: newLibDescField
                Layout.fillWidth: true
                Layout.fillHeight: true
                placeholderText: "简介说明（可选）"
                wrapMode: TextArea.Wrap
                color: Theme.textPrimary
                placeholderTextColor: Theme.textMuted
                background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
            }

            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                SoftButton { text: "取消"; variant: "secondary"; onClicked: createLibModal.open = false }
                SoftButton {
                    text: "立即创建"
                    variant: "primary"
                    onClicked: {
                        var res = Core.callCore("rag_create_library", {
                            "name": newLibNameField.text.trim(),
                            "lib_type": newLibTypeSeg.currentId,
                            "description": newLibDescField.text.trim(),
                            "activate_for_platform": root.platformId
                        })
                        if (res.ok) {
                            createLibModal.open = false
                            toastRequested("success", "已创建知识库: " + res.data.name)
                            root.refreshOverview()
                        } else if (res.error) {
                            toastRequested("error", res.error.message)
                        }
                    }
                }
            }
        }
    }

    FrostedModal {
        id: addNodeModal
        blurSourceItem: root.blurSourceItem
        modalWidth: 540
        modalHeight: 400
        onDismissRequested: addNodeModal.open = false

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10

            Text { text: "手动新增记忆节点"; font.pixelSize: 16; font.bold: true; color: Theme.textPrimary }

            TextArea {
                id: addContentArea
                Layout.fillWidth: true
                Layout.fillHeight: true
                placeholderText: "输入简练自然语言事实或用户偏好（1–3 句，必填）"
                wrapMode: TextArea.Wrap
                color: Theme.textPrimary
                placeholderTextColor: Theme.textMuted
                background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                TextField { id: addSubjectField; Layout.fillWidth: true; placeholderText: "Subject (如 mrapple / user)"; color: Theme.textPrimary; background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                TextField { id: addFactKeyField; Layout.fillWidth: true; placeholderText: "fact_key (如 infra:ssh:mrapple)"; color: Theme.textPrimary; background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                TextField { id: addTagsField; Layout.fillWidth: true; placeholderText: "tags (逗号分隔，如 ssh,ubuntu)"; color: Theme.textPrimary; background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
                TextField { id: addScopeField; Layout.preferredWidth: 140; text: "global"; placeholderText: "scope"; color: Theme.textPrimary; background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline } }
            }

            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                SoftButton { text: "取消"; variant: "secondary"; onClicked: addNodeModal.open = false }
                SoftButton {
                    text: "写入节点"
                    variant: "primary"
                    onClicked: {
                        if (!root.selectedLibrary) return
                        var res = Core.callCore("rag_add_node", {
                            "library_id": root.selectedLibrary.id,
                            "content": addContentArea.text.trim(),
                            "subject": addSubjectField.text.trim(),
                            "fact_key": addFactKeyField.text.trim(),
                            "scope": addScopeField.text.trim() || "global",
                            "tags": root.parseCsvList(addTagsField.text),
                            "weight": 1.0
                        })
                        if (res.ok) {
                            addNodeModal.open = false
                            toastRequested("success", "已写入节点（动作: " + (res.data.action || "insert_new") + "）")
                            root.refreshOverview()
                            root.refreshNodes()
                        } else if (res.error) {
                            toastRequested("error", res.error.message)
                        }
                    }
                }
            }
        }
    }

    FrostedModal {
        id: confirmModal
        blurSourceItem: root.blurSourceItem
        modalWidth: 420
        modalHeight: 200
        onDismissRequested: confirmModal.open = false

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 12
            Text { text: root.confirmTitle; font.pixelSize: 15; font.bold: true; color: Theme.textPrimary }
            Text { text: root.confirmMessage; font.pixelSize: 12; color: Theme.textSecondary; wrapMode: Text.Wrap; Layout.fillWidth: true; Layout.fillHeight: true }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                SoftButton { text: "取消"; variant: "secondary"; onClicked: confirmModal.open = false }
                SoftButton {
                    text: "确认执行"
                    variant: "danger"
                    onClicked: {
                        confirmModal.open = false
                        if (root.confirmCallback) {
                            var fn = root.confirmCallback
                            root.confirmCallback = null
                            fn()
                        }
                    }
                }
            }
        }
    }
}
