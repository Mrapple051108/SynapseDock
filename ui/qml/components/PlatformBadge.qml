import QtQuick
import QtQuick.Layouts
import AgentManage

Rectangle {
    id: root
    property string platformId: "antigravity"
    property string title: "Antigravity"
    property bool installed: false
    property bool writeSupported: false
    property bool selected: false
    property bool compact: false
    property int skillCount: 0
    property var quotaSummary: null
    signal clicked()

    implicitHeight: compact ? 52 : (quotaSummary ? 68 : 56)
    radius: Theme.liquidGlass ? 14 : 12
    Behavior on radius { NumberAnimation { duration: 200 } }
    color: selected ? Theme.accentSoft : (mouseArea.containsMouse ? Theme.glassElevated : Theme.glassSubtle)
    border.width: Theme.liquidGlass ? (selected ? 1.2 : 0) : (selected ? 1.5 : 1)
    border.color: selected ? Theme.accent : Theme.hairline
    scale: mouseArea.pressed ? 0.975 : 1.0

    Behavior on color { ColorAnimation { duration: 160 } }
    Behavior on border.color { ColorAnimation { duration: 160 } }
    Behavior on implicitHeight { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
    Behavior on scale { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }

    LiquidGlassOverlay {
        z: 20
        cornerRadius: root.radius
        active: Theme.liquidGlass
        hovered: mouseArea.containsMouse
        pressed: mouseArea.pressed
        tinted: root.selected
        intensity: root.selected ? 1.0 : 0.82
    }

    // Animated left active bar
    Rectangle {
        width: 3
        radius: 2
        anchors.left: parent.left
        anchors.leftMargin: 3
        anchors.verticalCenter: parent.verticalCenter
        height: root.selected ? (root.compact ? 22 : 30) : 0
        opacity: root.selected ? 1.0 : 0.0
        color: Theme.accent
        Behavior on height { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
        Behavior on opacity { NumberAnimation { duration: 180 } }
    }

    function quotaColor() {
        if (!quotaSummary) return Theme.textMuted
        if (quotaSummary.status_level === "danger") return Theme.danger
        if (quotaSummary.status_level === "warning") return Theme.warning
        if (quotaSummary.status_level === "ok") return Theme.success
        return Theme.textSecondary
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: root.compact ? 8 : 10
        anchors.rightMargin: root.compact ? 8 : 10
        spacing: root.compact ? 0 : 10

        // Real Platform Icon Container
        Rectangle {
            Layout.alignment: root.compact ? Qt.AlignHCenter | Qt.AlignVCenter : Qt.AlignVCenter
            width: 36
            height: 36
            radius: 11
            color: Theme.isDark
                ? (selected ? Qt.rgba(1, 1, 1, 0.11) : Qt.rgba(1, 1, 1, 0.06))
                : (selected ? Qt.rgba(1, 1, 1, 0.96) : Qt.rgba(1, 1, 1, 0.86))
            border.width: selected ? 1.4 : 1
            border.color: selected ? Theme.accent : Theme.hairline
            scale: root.selected ? 1.04 : (mouseArea.containsMouse ? 1.02 : 1.0)
            Behavior on scale { NumberAnimation { duration: 180; easing.type: Easing.OutBack; easing.overshoot: 1.2 } }
            Behavior on border.color { ColorAnimation { duration: 150 } }
            Behavior on color { ColorAnimation { duration: 150 } }

            // Soft active halo behind icon
            Rectangle {
                anchors.centerIn: parent
                width: parent.width - 4
                height: parent.height - 4
                radius: 9
                color: Theme.accent
                opacity: root.selected ? (Theme.isDark ? 0.16 : 0.08) : 0.0
                Behavior on opacity { NumberAnimation { duration: 180 } }
            }

            Image {
                anchors.centerIn: parent
                width: 24
                height: 24
                sourceSize: Qt.size(64, 64)
                source: "image://platformicon/" + root.platformId + "?" + Core.iconRevision
                fillMode: Image.PreserveAspectFit
                smooth: true
                mipmap: true
                cache: true
            }

            // Live status dot
            Rectangle {
                width: 9
                height: 9
                radius: 4.5
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.rightMargin: -2
                anchors.bottomMargin: -2
                color: root.installed ? Theme.success : Theme.textMuted
                border.width: 1.8
                border.color: Theme.windowBg
            }
        }

        ColumnLayout {
            visible: !root.compact
            Layout.fillWidth: true
            spacing: 3

            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Text {
                    text: root.title
                    font.pixelSize: 13
                    font.weight: selected ? Font.DemiBold : Font.Medium
                    color: Theme.textPrimary
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }

                // Quota badge pill
                Rectangle {
                    visible: root.quotaSummary !== null && root.quotaSummary !== undefined
                    radius: 999
                    color: {
                        if (!root.quotaSummary) return Theme.glassBg
                        if (root.quotaSummary.status_level === "ok") return Theme.successSoft
                        if (root.quotaSummary.status_level === "warning") return Theme.warningSoft
                        if (root.quotaSummary.status_level === "danger") return Theme.dangerSoft
                        return Theme.accentSoft
                    }
                    implicitWidth: qTxt.implicitWidth + 10
                    implicitHeight: 18
                    Text {
                        id: qTxt
                        anchors.centerIn: parent
                        text: root.quotaSummary ? (root.quotaSummary.badge_text || "") : ""
                        font.pixelSize: 10
                        font.weight: Font.DemiBold
                        color: root.quotaColor()
                    }
                }
            }

            Text {
                text: {
                    var base = root.installed
                        ? (root.writeSupported ? (root.skillCount + " Skills") : ("只读 · " + root.skillCount + " Skills"))
                        : "未安装"
                    if (root.quotaSummary && root.quotaSummary.sub_text) {
                        return base + " · " + root.quotaSummary.sub_text
                    }
                    return base
                }
                font.pixelSize: 10
                color: Theme.textSecondary
                elide: Text.ElideRight
                Layout.fillWidth: true
            }

            // Mini quota progress bar (for percentage-based quota like Codex)
            Rectangle {
                visible: root.quotaSummary && root.quotaSummary.usage_percent !== null && root.quotaSummary.usage_percent !== undefined
                Layout.fillWidth: true
                height: 3
                radius: 2
                color: Theme.hairline
                Rectangle {
                    height: parent.height
                    radius: 2
                    width: {
                        var pct = (root.quotaSummary && root.quotaSummary.usage_percent) ? Number(root.quotaSummary.usage_percent) : 0
                        return Math.max(parent.width * Math.min(1.0, pct / 100.0), pct > 0 ? 4 : 0)
                    }
                    color: root.quotaColor()
                    Behavior on width { NumberAnimation { duration: 300; easing.type: Easing.OutCubic } }
                }
            }
        }
    }

    MouseArea {
        id: mouseArea
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: root.clicked()
    }
}
