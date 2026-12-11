import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import AgentManage

Item {
    id: root
    property var blocks: []
    property string renderedHtml: ""
    property string rawMarkdown: ""
    property bool showRaw: false

    property var rawChunks: []

    function rebuildRawChunks() {
        var text = (rawMarkdown || "").replace(/\r\n/g, "\n")
        if (text.length === 0) {
            rawChunks = ["(文档为空)"]
            return
        }
        var lines = text.split("\n")
        var chunks = []
        var step = 35
        for (var i = 0; i < lines.length; i += step) {
            chunks.push(lines.slice(i, i + step).join("\n"))
        }
        rawChunks = chunks
    }

    function resetScroll() {
        Qt.callLater(function() {
            if (richList.count > 0) richList.positionViewAtBeginning()
            if (rawList.count > 0) rawList.positionViewAtBeginning()
        })
    }

    onBlocksChanged: resetScroll()
    onRawMarkdownChanged: {
        rebuildRawChunks()
        resetScroll()
    }
    onShowRawChanged: resetScroll()
    Component.onCompleted: rebuildRawChunks()

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        RowLayout {
            Layout.fillWidth: true
            spacing: 6

            IconGlyph {
                name: root.showRaw ? "code" : "eye"
                size: 14
                color: Theme.textSecondary
            }
            Text {
                text: root.showRaw ? "Markdown 源码" : "富文本渲染视图"
                font.pixelSize: 12
                font.weight: Font.DemiBold
                color: Theme.textSecondary
            }

            Item { Layout.fillWidth: true }

            IconButton {
                iconName: "copy"
                tooltip: "复制 Markdown 原文"
                variant: "secondary"
                buttonSize: 28
                iconSize: 14
                onClicked: Core.copyToClipboard(root.rawMarkdown)
            }

            SegmentedControl {
                currentId: root.showRaw ? "raw" : "rich"
                itemHeight: 24
                itemPadding: 9
                items: [
                    { id: "rich", label: "渲染", icon: "eye" },
                    { id: "raw", label: "源码", icon: "code" }
                ]
                onSelected: function(id) { root.showRaw = (id === "raw") }
            }
        }

        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: 12
            color: Theme.inputBg
            border.width: 1
            border.color: Theme.hairline
            clip: true

            // Virtualized Block ListView for Rendered Markdown (safe against fast-scroll & large docs)
            ListView {
                id: richList
                anchors.fill: parent
                anchors.margins: 10
                opacity: !root.showRaw ? 1.0 : 0.0
                visible: opacity > 0.01
                Behavior on opacity { NumberAnimation { duration: 170; easing.type: Easing.OutCubic } }
                model: root.blocks || []
                spacing: 6
                cacheBuffer: 1200
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Item {
                    width: richList.width - 10
                    implicitHeight: blockLoader.height

                    Loader {
                        id: blockLoader
                        width: parent.width
                        property var blockData: modelData
                        sourceComponent: {
                            var k = blockData ? blockData.kind : "paragraph"
                            if (k === "code") return codeBlockComp
                            if (k === "blockquote") return quoteBlockComp
                            if (k === "rule") return ruleBlockComp
                            if (k === "frontmatter") return fmBlockComp
                            return htmlBlockComp
                        }
                    }

                    Component {
                        id: htmlBlockComp
                        Text {
                            width: parent ? parent.width : 300
                            text: blockData ? blockData.html : ""
                            textFormat: Text.RichText
                            wrapMode: Text.Wrap
                            color: Theme.textPrimary
                            font.family: "Microsoft YaHei UI"
                            font.pixelSize: 13
                            onLinkActivated: function(url) { Qt.openUrlExternally(url) }
                            HoverHandler {
                                cursorShape: parent.hoveredLink.length > 0 ? Qt.PointingHandCursor : Qt.ArrowCursor
                            }
                        }
                    }

                    Component {
                        id: fmBlockComp
                        Rectangle {
                            width: parent ? parent.width : 300
                            implicitHeight: fmText.implicitHeight + 16
                            radius: 9
                            color: Theme.accentSoft
                            border.width: 1
                            border.color: Theme.glassBorder
                            Text {
                                id: fmText
                                anchors.fill: parent
                                anchors.margins: 8
                                text: blockData ? blockData.html : ""
                                textFormat: Text.RichText
                                wrapMode: Text.Wrap
                                color: Theme.textPrimary
                            }
                        }
                    }

                    Component {
                        id: quoteBlockComp
                        Rectangle {
                            width: parent ? parent.width : 300
                            implicitHeight: qtText.implicitHeight + 14
                            radius: 8
                            color: Theme.glassSubtle
                            Rectangle {
                                width: 3
                                anchors.left: parent.left
                                anchors.top: parent.top
                                anchors.bottom: parent.bottom
                                anchors.margins: 4
                                radius: 2
                                color: Theme.accent
                            }
                            Text {
                                id: qtText
                                anchors.fill: parent
                                anchors.leftMargin: 14
                                anchors.rightMargin: 10
                                anchors.topMargin: 7
                                anchors.bottomMargin: 7
                                text: blockData ? blockData.html : ""
                                textFormat: Text.RichText
                                wrapMode: Text.Wrap
                                color: Theme.textSecondary
                                onLinkActivated: function(url) { Qt.openUrlExternally(url) }
                            }
                        }
                    }

                    Component {
                        id: codeBlockComp
                        Rectangle {
                            width: parent ? parent.width : 300
                            implicitHeight: codeCol.implicitHeight + 16
                            radius: 9
                            color: Theme.isDark ? "#131924" : "#EDF2FA"
                            border.width: 1
                            border.color: Theme.hairline

                            ColumnLayout {
                                id: codeCol
                                anchors.fill: parent
                                anchors.margins: 8
                                spacing: 4

                                RowLayout {
                                    Layout.fillWidth: true
                                    Text {
                                        text: (blockData && blockData.language.length > 0) ? blockData.language : "code"
                                        font.family: "Cascadia Mono"
                                        font.pixelSize: 10
                                        font.weight: Font.DemiBold
                                        color: Theme.accent
                                    }
                                    Item { Layout.fillWidth: true }
                                    IconButton {
                                        iconName: "copy"
                                        tooltip: "复制此代码块"
                                        variant: "ghost"
                                        buttonSize: 22
                                        iconSize: 12
                                        onClicked: if (blockData) Core.copyToClipboard(blockData.plain_text)
                                    }
                                }

                                Text {
                                    Layout.fillWidth: true
                                    text: blockData ? blockData.plain_text : ""
                                    textFormat: Text.PlainText
                                    wrapMode: Text.WrapAnywhere
                                    font.family: "Cascadia Mono"
                                    font.pixelSize: 12
                                    color: Theme.isDark ? "#C6DAFF" : "#223A82"
                                }
                            }
                        }
                    }

                    Component {
                        id: ruleBlockComp
                        Item {
                            width: parent ? parent.width : 300
                            height: 14
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                width: parent.width
                                height: 1
                                color: Theme.hairline
                            }
                        }
                    }
                }
            }

            // Virtualized Chunked ListView for Raw Markdown Source
            ListView {
                id: rawList
                anchors.fill: parent
                anchors.margins: 10
                opacity: root.showRaw ? 1.0 : 0.0
                visible: opacity > 0.01
                Behavior on opacity { NumberAnimation { duration: 170; easing.type: Easing.OutCubic } }
                model: root.rawChunks
                spacing: 0
                cacheBuffer: 1000
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Text {
                    width: rawList.width - 10
                    text: modelData
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    font.family: "Cascadia Mono"
                    font.pixelSize: 12
                    color: Theme.textPrimary
                }
            }
        }
    }
}
