import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import AgentManage

FrostedModal {
    id: modal
    modalWidth: 740
    modalHeight: 560

    property var settingsData: ({})
    property var daemonData: ({})
    property var keysList: []
    property var auditLogs: []
    property string activeTab: "network" // network | keys | audit
    property string lastCreatedKeyMsg: ""

    signal settingsSaved()
    signal toastRequested(string kind, string text)

    function openModal() {
        refreshAll()
        modal.open = true
    }

    function refreshAll() {
        var sRes = Core.callCore("rag_get_overview", {})
        if (sRes.ok && sRes.data) {
            settingsData = sRes.data.settings || ({})
            daemonData = sRes.data.daemon || ({})
            syncNetworkFields()
        }
        var kRes = Core.callCore("rag_list_keys", {})
        if (kRes.ok) keysList = kRes.data || []
        var aRes = Core.callCore("rag_list_audit_logs", { "limit": 60 })
        if (aRes.ok) auditLogs = aRes.data || []
    }

    function syncNetworkFields() {
        lanToggle.checked = !!settingsData.lan_enabled
        tlsToggle.checked = settingsData.lan_tls !== false
        localPortField.text = String(settingsData.local_port || 17654)
        lanPortField.text = String(settingsData.lan_port || 17655)
        cidrsField.text = (settingsData.lan_cidrs || ["192.168.0.0/16", "10.0.0.0/8"]).join(", ")
        mirrorField.text = settingsData.mirror_base || "https://hf-mirror.com"
    }

    function hasActiveLanKey() {
        for (var i = 0; i < keysList.length; i++) {
            var k = keysList[i]
            if (k && k.allow_lan && (k.revoked_at === null || k.revoked_at === undefined)) {
                return true
            }
        }
        return false
    }

    function saveNetworkSettings() {
        var localPort = Number(localPortField.text)
        var lanPort = Number(lanPortField.text)
        if (!localPort || localPort < 1024 || localPort > 65535) {
            toastRequested("warning", "本机监听端口须为 1024–65535 之间的有效端口号")
            return
        }
        if (lanToggle.checked && (!lanPort || lanPort < 1024 || lanPort > 65535)) {
            toastRequested("warning", "局域网端口须为 1024–65535 之间的有效端口号")
            return
        }
        if (lanToggle.checked && localPort === lanPort) {
            toastRequested("warning", "本机监听端口与局域网端口不能相同，请修改后再保存")
            return
        }
        var cidrs = []
        var raw = cidrsField.text.split(",")
        for (var i = 0; i < raw.length; i++) {
            var t = raw[i].trim()
            if (t.length > 0) cidrs.push(t)
        }
        if (lanToggle.checked && cidrs.length === 0) {
            toastRequested("warning", "开启局域网远程调用时，CIDR 白名单不能为空（如 192.168.0.0/16）")
            return
        }
        var next = {
            "local_port": localPort,
            "lan_enabled": lanToggle.checked,
            "lan_port": lanPort || 17655,
            "lan_tls": tlsToggle.checked,
            "lan_cidrs": cidrs,
            "custom_embed_dir": settingsData.custom_embed_dir || null,
            "custom_rerank_dir": settingsData.custom_rerank_dir || null,
            "mirror_base": mirrorField.text.trim().length > 0 ? mirrorField.text.trim() : null,
            "reranker_variant": settingsData.reranker_variant || "q8"
        }
        var res = Core.callCore("rag_update_settings", { "settings": next })
        if (res.ok) {
            var lanBound = !!(res.data && res.data.daemon && res.data.daemon.lan_endpoint)
            if (lanToggle.checked && !lanBound) {
                toastRequested("warning", "配置已保存，但局域网端口 " + next.lan_port + " 未能绑定（可能被占用），请更换端口重试")
            } else if (lanToggle.checked && !hasActiveLanKey()) {
                toastRequested("warning", "已开启局域网监听（" + res.data.daemon.lan_endpoint + "），请前往「Ed25519 密钥管理」签发支持 LAN 的密钥")
            } else {
                toastRequested("success", lanToggle.checked ? ("已开启局域网远程调用：" + res.data.daemon.lan_endpoint) : "已保存 RAG 监听与局域网安全配置")
            }
            refreshAll()
            settingsSaved()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function createNewKey() {
        var lbl = newKeyLabel.text.trim()
        if (lbl.length === 0) {
            toastRequested("warning", "请填写密钥备注名称")
            return
        }
        var mode = newKeyModeSeg.currentId
        var plats = []
        if (mode === "per_platform") {
            plats = [newKeyPlatSeg.currentId]
        } else {
            if (chkAg.checked) plats.push("antigravity")
            if (chkCodex.checked) plats.push("codex")
            if (chkDsh.checked) plats.push("dsh")
        }
        if (plats.length === 0) {
            toastRequested("warning", "请至少选择一个允许平台")
            return
        }
        var mask = 127 // full_agent
        if (newKeyPresetSeg.currentId === "readonly") mask = 3
        else if (newKeyPresetSeg.currentId === "append_only") mask = 7
        else if (newKeyPresetSeg.currentId === "maintainer") mask = 31

        var res = Core.callCore("rag_create_key", {
            "label": lbl,
            "key_mode": mode,
            "allowed_platforms": plats,
            "max_perm_mask": mask,
            "allow_lan": newKeyLanSwitch.checked
        })
        if (res.ok && res.data) {
            var fp = res.data.key_file_path || ""
            lastCreatedKeyMsg = "已签发密钥 " + res.data.key_info.key_id + "，私钥文件已保存至：" + fp
            newKeyLabel.text = ""
            toastRequested("success", "已签发 Ed25519 密钥对（服务端仅存公钥）")
            refreshAll()
            settingsSaved()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    function revokeKey(keyId) {
        var res = Core.callCore("rag_revoke_key", { "key_id": keyId })
        if (res.ok) {
            toastRequested("info", "已吊销密钥: " + keyId)
            refreshAll()
            settingsSaved()
        } else if (res.error) {
            toastRequested("error", res.error.message)
        }
    }

    onDismissRequested: modal.open = false

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 18
        spacing: 12

        RowLayout {
            Layout.fillWidth: true
            Text {
                text: "RAG 局域网开放、Ed25519 公私钥与审计中心"
                font.pixelSize: 16
                font.bold: true
                color: Theme.textPrimary
                Layout.fillWidth: true
            }
            IconButton {
                iconName: "close"
                tooltip: "关闭"
                variant: "ghost"
                onClicked: modal.open = false
            }
        }

        SegmentedControl {
            items: [
                { id: "network", label: "局域网与 TLS" },
                { id: "keys", label: "Ed25519 密钥管理" },
                { id: "audit", label: "访问审计日志" }
            ]
            currentId: modal.activeTab
            onSelected: function(id) {
                if (modal.activeTab !== id) {
                    modal.activeTab = id
                    secTabAnim.restart()
                }
            }
        }

        StackLayout {
            id: secTabStack
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: modal.activeTab === "network" ? 0 : (modal.activeTab === "keys" ? 1 : 2)
            transform: Translate { id: secTabTranslate; y: 0 }

            ParallelAnimation {
                id: secTabAnim
                NumberAnimation { target: secTabStack; property: "opacity"; from: 0.25; to: 1.0; duration: 200; easing.type: Easing.OutCubic }
                NumberAnimation { target: secTabTranslate; property: "y"; from: 8; to: 0; duration: 220; easing.type: Easing.OutCubic }
            }

            // Tab 0: Network & TLS
            ScrollView {
                clip: true
                contentWidth: availableWidth
                ColumnLayout {
                    width: parent.width
                    spacing: 10

                    GlassCard {
                        Layout.fillWidth: true
                        implicitHeight: lanCol.implicitHeight + 24
                        ColumnLayout {
                            id: lanCol
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 10

                            RowLayout {
                                Layout.fillWidth: true
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2
                                    Text { text: "开放局域网远程调用（默认关闭）"; font.pixelSize: 13; font.bold: true; color: Theme.textPrimary }
                                    Text { text: "开启后局域网设备须携带有效 Ed25519 私钥签名且命中 CIDR 白名单方可访问"; font.pixelSize: 11; color: Theme.textSecondary }
                                }
                                SoftSwitch {
                                    id: lanToggle
                                    onToggled: function(nextVal) {
                                        checked = nextVal
                                        if (nextVal) {
                                            if (!modal.hasActiveLanKey()) {
                                                toastRequested("warning", "已打开局域网开关，请点击底部「保存并应用配置」生效；并前往「Ed25519 密钥管理」签发允许 LAN 的密钥")
                                            } else if (cidrsField.text.trim().length === 0) {
                                                toastRequested("warning", "请先填写允许的局域网 CIDR 白名单（如 192.168.0.0/16）后再保存")
                                            } else {
                                                toastRequested("info", "已打开局域网开关，点击「保存并应用配置」后重启守护进程生效")
                                            }
                                        } else {
                                            toastRequested("info", "已关闭局域网开关，点击「保存并应用配置」生效")
                                        }
                                    }
                                }
                            }

                            Rectangle {
                                visible: lanToggle.checked && !modal.hasActiveLanKey()
                                Layout.fillWidth: true
                                implicitHeight: lanHintRow.implicitHeight + 12
                                radius: 8
                                color: Theme.warningSoft
                                border.width: 1
                                border.color: Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.35)
                                RowLayout {
                                    id: lanHintRow
                                    anchors.fill: parent
                                    anchors.margins: 6
                                    spacing: 8
                                    IconGlyph { name: "warning"; size: 13; color: Theme.warning }
                                    Text {
                                        text: "当前尚无启用 LAN 权限的有效 Ed25519 密钥，远端设备将无法通过签名鉴权。"
                                        font.pixelSize: 11
                                        color: Theme.textPrimary
                                        wrapMode: Text.Wrap
                                        Layout.fillWidth: true
                                    }
                                    SoftButton {
                                        text: "去签发密钥"
                                        variant: "secondary"
                                        fontSize: 10
                                        horizontalPadding: 8
                                        verticalPadding: 2
                                        onClicked: {
                                            modal.activeTab = "keys"
                                            newKeyLanSwitch.checked = true
                                            secTabAnim.restart()
                                        }
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 3
                                    Text { text: "本机监听端口"; font.pixelSize: 11; color: Theme.textSecondary }
                                    TextField {
                                        id: localPortField
                                        Layout.fillWidth: true
                                        color: Theme.textPrimary
                                        background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 3
                                    Text { text: "局域网端口"; font.pixelSize: 11; color: Theme.textSecondary }
                                    TextField {
                                        id: lanPortField
                                        Layout.fillWidth: true
                                        color: Theme.textPrimary
                                        background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                                    }
                                }
                                RowLayout {
                                    spacing: 6
                                    Text { text: "强制 HTTPS 自签名 TLS"; font.pixelSize: 11; color: Theme.textPrimary }
                                    SoftSwitch {
                                        id: tlsToggle
                                        checked: true
                                        onToggled: function(nextVal) {
                                            checked = nextVal
                                            if (!nextVal) {
                                                toastRequested("warning", "已关闭局域网 HTTPS TLS 加密（仅建议在可信内网调试，保存后生效）")
                                            }
                                        }
                                    }
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 3
                                Text { text: "允许的局域网 CIDR 白名单（逗号分隔）"; font.pixelSize: 11; color: Theme.textSecondary }
                                TextField {
                                    id: cidrsField
                                    Layout.fillWidth: true
                                    color: Theme.textPrimary
                                    background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 3
                                Text { text: "ONNX 模型下载镜像源"; font.pixelSize: 11; color: Theme.textSecondary }
                                TextField {
                                    id: mirrorField
                                    Layout.fillWidth: true
                                    color: Theme.textPrimary
                                    background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                                }
                            }

                            Rectangle {
                                visible: !!(modal.daemonData && modal.daemonData.tls_fingerprint)
                                Layout.fillWidth: true
                                implicitHeight: fpRow.implicitHeight + 14
                                radius: 8
                                color: Theme.accentSoft
                                RowLayout {
                                    id: fpRow
                                    anchors.fill: parent
                                    anchors.margins: 7
                                    spacing: 8
                                    Text {
                                        text: "TLS SHA-256 指纹: " + (modal.daemonData.tls_fingerprint || "")
                                        font.pixelSize: 10
                                        font.family: "Consolas"
                                        color: Theme.accent
                                        elide: Text.ElideMiddle
                                        Layout.fillWidth: true
                                    }
                                    SoftButton {
                                        text: "复制"
                                        variant: "secondary"
                                        fontSize: 10
                                        onClicked: {
                                            Core.copyToClipboard(modal.daemonData.tls_fingerprint || "")
                                            toastRequested("info", "已复制 TLS 证书指纹")
                                        }
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                Item { Layout.fillWidth: true }
                                SoftButton {
                                    text: "保存并应用配置"
                                    variant: "primary"
                                    onClicked: modal.saveNetworkSettings()
                                }
                            }
                        }
                    }
                }
            }

            // Tab 1: Ed25519 Keys
            ColumnLayout {
                spacing: 10

                GlassCard {
                    Layout.fillWidth: true
                    implicitHeight: keyFormCol.implicitHeight + 20
                    ColumnLayout {
                        id: keyFormCol
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            TextField {
                                id: newKeyLabel
                                placeholderText: "密钥备注（如：Antigravity 本机 / 书房 Linux 设备）"
                                Layout.fillWidth: true
                                color: Theme.textPrimary
                                placeholderTextColor: Theme.textMuted
                                background: Rectangle { radius: 8; color: Theme.glassSubtle; border.width: 1; border.color: Theme.hairline }
                            }
                            SegmentedControl {
                                id: newKeyModeSeg
                                items: [
                                    { id: "per_platform", label: "单平台专用" },
                                    { id: "shared", label: "多平台共用" }
                                ]
                                currentId: "per_platform"
                                onSelected: function(id) { currentId = id }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8

                            SegmentedControl {
                                id: newKeyPlatSeg
                                visible: newKeyModeSeg.currentId === "per_platform"
                                items: [
                                    { id: "antigravity", label: "Antigravity" },
                                    { id: "codex", label: "Codex" },
                                    { id: "dsh", label: "dsh" }
                                ]
                                currentId: "antigravity"
                                onSelected: function(id) { currentId = id }
                            }

                            RowLayout {
                                visible: newKeyModeSeg.currentId === "shared"
                                spacing: 6
                                CheckBox { id: chkAg; text: "Antigravity"; checked: true }
                                CheckBox { id: chkCodex; text: "Codex"; checked: true }
                                CheckBox { id: chkDsh; text: "dsh"; checked: true }
                            }

                            Item { Layout.fillWidth: true }

                            SegmentedControl {
                                id: newKeyPresetSeg
                                items: [
                                    { id: "readonly", label: "只读" },
                                    { id: "append_only", label: "仅新增" },
                                    { id: "maintainer", label: "无批量" },
                                    { id: "full_agent", label: "全权" }
                                ]
                                currentId: "full_agent"
                                onSelected: function(id) { currentId = id }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            Text { text: "允许用于局域网远程调用"; font.pixelSize: 11; color: Theme.textSecondary }
                            SoftSwitch {
                                id: newKeyLanSwitch
                                checked: false
                                onToggled: function(nextVal) { checked = nextVal }
                            }
                            Item { Layout.fillWidth: true }
                            SoftButton {
                                text: "签发 Ed25519 密钥对"
                                variant: "primary"
                                onClicked: modal.createNewKey()
                            }
                        }

                        Text {
                            visible: modal.lastCreatedKeyMsg.length > 0
                            text: modal.lastCreatedKeyMsg
                            font.pixelSize: 11
                            color: Theme.success
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                        }
                    }
                }

                ListView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 6
                    model: modal.keysList
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                    delegate: Rectangle {
                        width: ListView.view.width - 6
                        height: kRow.implicitHeight + 14
                        radius: 10
                        color: Theme.glassSubtle
                        border.width: 1
                        border.color: Theme.hairline

                        RowLayout {
                            id: kRow
                            anchors.fill: parent
                            anchors.margins: 8
                            spacing: 8
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                RowLayout {
                                    spacing: 6
                                    Text { text: modelData.label || modelData.key_id; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
                                    Text { text: modelData.key_id; font.pixelSize: 10; font.family: "Consolas"; color: Theme.textMuted }
                                    Rectangle {
                                        radius: 999
                                        implicitWidth: modeT.implicitWidth + 10
                                        implicitHeight: 16
                                        color: Theme.accentSoft
                                        Text { id: modeT; anchors.centerIn: parent; text: modelData.key_mode === "shared" ? "共用" : "单平台"; font.pixelSize: 9; color: Theme.accent }
                                    }
                                    Rectangle {
                                        visible: !!modelData.allow_lan
                                        radius: 999
                                        implicitWidth: lanT.implicitWidth + 10
                                        implicitHeight: 16
                                        color: Theme.warningSoft
                                        Text { id: lanT; anchors.centerIn: parent; text: "LAN"; font.pixelSize: 9; color: Theme.warning }
                                    }
                                }
                                Text {
                                    text: "平台: " + (modelData.allowed_platforms || []).join(", ") + " · 权限掩码: " + modelData.max_perm_mask
                                    font.pixelSize: 10
                                    color: Theme.textSecondary
                                }
                            }
                            Text {
                                visible: modelData.revoked_at !== null && modelData.revoked_at !== undefined
                                text: "已吊销"
                                font.pixelSize: 11
                                color: Theme.danger
                            }
                            SoftButton {
                                visible: modelData.revoked_at === null || modelData.revoked_at === undefined
                                text: "吊销"
                                variant: "danger"
                                fontSize: 11
                                onClicked: modal.revokeKey(modelData.key_id)
                            }
                        }
                    }
                }
            }

            // Tab 2: Audit Logs
            ListView {
                clip: true
                spacing: 5
                model: modal.auditLogs
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                delegate: Rectangle {
                    width: ListView.view.width - 6
                    height: 36
                    radius: 8
                    color: Theme.glassSubtle
                    border.width: 1
                    border.color: Theme.hairline
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        spacing: 8
                        Rectangle {
                            radius: 6
                            implicitWidth: 34; implicitHeight: 20
                            color: modelData.status_code < 400 ? Theme.successSoft : Theme.dangerSoft
                            Text {
                                anchors.centerIn: parent
                                text: String(modelData.status_code)
                                font.pixelSize: 10; font.bold: true
                                color: modelData.status_code < 400 ? Theme.success : Theme.danger
                            }
                        }
                        Text { text: modelData.action || ""; font.pixelSize: 11; font.family: "Consolas"; color: Theme.textPrimary; Layout.fillWidth: true; elide: Text.ElideRight }
                        Text { text: (modelData.claimed_platform || "-") + " · " + (modelData.remote_ip || ""); font.pixelSize: 10; color: Theme.textSecondary }
                        Text { text: String(modelData.latency_ms || 0) + " ms"; font.pixelSize: 10; color: Theme.textMuted }
                    }
                }
            }
        }
    }
}
