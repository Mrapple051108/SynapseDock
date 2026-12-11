import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import AgentManage

Item {
    id: root
    anchors.fill: parent
    visible: modalWrap.visible
    z: 99

    property Item blurSourceItem: null
    property bool openState: false

    property string mode: "restriction" // restriction | conflict
    property string titleText: ""
    property string messageText: ""
    property var matches: []
    property string suggestedRename: ""
    property var pendingCallback: null

    function openRestriction(title, message, matchList, onForceEnable) {
        mode = "restriction"
        titleText = title
        messageText = message
        matches = matchList || []
        pendingCallback = onForceEnable
        openState = true
    }

    function openConflict(title, message, renameName, onResolve) {
        mode = "conflict"
        titleText = title
        messageText = message
        suggestedRename = renameName || ""
        matches = []
        pendingCallback = onResolve
        openState = true
    }

    function closeModal() {
        openState = false
        pendingCallback = null
    }

    FrostedModal {
        id: modalWrap
        anchors.fill: parent
        open: root.openState
        blurSourceItem: root.blurSourceItem
        dismissOnBackdropClick: false
        modalWidth: 540
        modalHeight: col.implicitHeight + 44
        cornerRadius: 18

        ColumnLayout {
            id: col
            anchors.fill: parent
            anchors.margins: 22
            spacing: 14

            RowLayout {
                spacing: 10
                Rectangle {
                    width: 32
                    height: 32
                    radius: 10
                    color: Theme.warningSoft
                    Text {
                        anchors.centerIn: parent
                        text: "!"
                        font.pixelSize: 16
                        font.bold: true
                        color: Theme.warning
                    }
                }
                Text {
                    text: root.titleText
                    font.pixelSize: 16
                    font.bold: true
                    color: Theme.textPrimary
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                }
            }

            Text {
                text: root.messageText
                font.pixelSize: 13
                color: Theme.textSecondary
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }

            Rectangle {
                visible: root.mode === "restriction" && root.matches.length > 0
                Layout.fillWidth: true
                implicitHeight: Math.min(180, matchCol.implicitHeight + 16)
                radius: 11
                color: Theme.glassSubtle
                border.width: 1
                border.color: Theme.hairline

                Flickable {
                    anchors.fill: parent
                    anchors.margins: 8
                    contentHeight: matchCol.implicitHeight
                    clip: true

                    ColumnLayout {
                        id: matchCol
                        width: parent.width
                        spacing: 6
                        Repeater {
                            model: root.matches
                            delegate: RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                Rectangle {
                                    radius: 6
                                    color: Theme.warningSoft
                                    implicitWidth: tagTxt.implicitWidth + 10
                                    implicitHeight: 20
                                    Text {
                                        id: tagTxt
                                        anchors.centerIn: parent
                                        text: modelData.target_platform || ""
                                        font.pixelSize: 11
                                        color: Theme.warning
                                    }
                                }
                                Text {
                                    text: (modelData.rule_name || "") + " (第" + (modelData.line_number || 1) + "行): " + (modelData.matched_text || "")
                                    font.pixelSize: 12
                                    color: Theme.textPrimary
                                    Layout.fillWidth: true
                                    elide: Text.ElideRight
                                }
                            }
                        }
                    }
                }
            }

            Rectangle {
                visible: root.mode === "conflict" && root.suggestedRename.length > 0
                Layout.fillWidth: true
                implicitHeight: 38
                radius: 10
                color: Theme.accentSoft
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    anchors.left: parent.left
                    anchors.leftMargin: 12
                    text: "自动重命名建议：" + root.suggestedRename
                    font.pixelSize: 12
                    color: Theme.accent
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Item { Layout.fillWidth: true }

                SoftButton {
                    text: "取消"
                    variant: "secondary"
                    onClicked: root.closeModal()
                }

                SoftButton {
                    visible: root.mode === "restriction"
                    text: "仍然启用"
                    variant: "warning"
                    onClicked: {
                        var cb = root.pendingCallback
                        root.closeModal()
                        if (cb) cb()
                    }
                }

                SoftButton {
                    visible: root.mode === "conflict"
                    text: "重命名保留两者"
                    variant: "primary"
                    onClicked: {
                        var cb = root.pendingCallback
                        root.closeModal()
                        if (cb) cb("rename")
                    }
                }

                SoftButton {
                    visible: root.mode === "conflict"
                    text: "备份原项并覆盖"
                    variant: "danger"
                    onClicked: {
                        var cb = root.pendingCallback
                        root.closeModal()
                        if (cb) cb("overwrite")
                    }
                }
            }
        }
    }
}
