import QtQuick
import QtQuick.Layouts
import AgentManage

GlassCard {
    id: root
    property string title: ""
    property string subtitle: ""
    property string badgeText: ""
    property string iconName: ""
    property bool expanded: false
    property color accentFill: "transparent"
    default property alias bodyContent: bodyColumn.data
    property alias headerActions: actionsRow.data

    cornerRadius: Theme.radiusCard
    customFill: accentFill
    clip: true

    implicitHeight: headerRow.implicitHeight + 20 + (expanded ? (bodyWrap.implicitHeight + 10) : 0)
    Behavior on implicitHeight { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 10
        spacing: 8

        RowLayout {
            id: headerRow
            Layout.fillWidth: true
            spacing: 8

            Item {
                Layout.fillWidth: true
                implicitHeight: Math.max(30, titleCol.implicitHeight)

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.expanded = !root.expanded
                }

                RowLayout {
                    anchors.fill: parent
                    spacing: 9

                    IconGlyph {
                        name: "chevronRight"
                        size: 14
                        color: Theme.textSecondary
                        rotation: root.expanded ? 90 : 0
                        Behavior on rotation { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                    }

                    Rectangle {
                        visible: root.iconName.length > 0
                        width: 28
                        height: 28
                        radius: 8
                        color: Theme.accentSoft
                        IconGlyph {
                            anchors.centerIn: parent
                            name: root.iconName
                            size: 14
                            color: Theme.accent
                        }
                    }

                    ColumnLayout {
                        id: titleCol
                        Layout.fillWidth: true
                        spacing: 1
                        RowLayout {
                            spacing: 8
                            Text {
                                text: root.title
                                font.pixelSize: 13
                                font.weight: Font.DemiBold
                                color: Theme.textPrimary
                            }
                            Rectangle {
                                visible: root.badgeText.length > 0
                                radius: 999
                                color: Theme.accentSoft
                                implicitWidth: bTxt.implicitWidth + 12
                                implicitHeight: 19
                                Text {
                                    id: bTxt
                                    anchors.centerIn: parent
                                    text: root.badgeText
                                    font.pixelSize: 10
                                    font.weight: Font.Medium
                                    color: Theme.accent
                                }
                            }
                        }
                        Text {
                            visible: root.subtitle.length > 0
                            text: root.subtitle
                            font.pixelSize: 11
                            color: Theme.textMuted
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                        }
                    }
                }
            }

            RowLayout {
                id: actionsRow
                spacing: 6
            }
        }

        Item {
            id: bodyWrap
            Layout.fillWidth: true
            implicitHeight: bodyColumn.implicitHeight
            visible: root.expanded || opacity > 0.01
            opacity: root.expanded ? 1.0 : 0.0
            Behavior on opacity { NumberAnimation { duration: 160 } }

            ColumnLayout {
                id: bodyColumn
                width: parent.width
                spacing: 8
            }
        }
    }
}
