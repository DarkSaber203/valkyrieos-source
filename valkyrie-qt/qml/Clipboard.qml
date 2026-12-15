import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Clipboard history tray popup (taskbar icon or Super+V): Plasma-inspired tray-anchored panel
// with header (Clear, Pin), live search, crisp image thumbnails, and click-to-copy.
PanelWindow {
    id: win
    shell: look
    scope: "valkyrie-quick-settings"
    spot: history.spot
    fromEnd: true
    keyboard: true
    quits: false
    panelWidth: 380
    panelHeight: 500

    onDismissing: {}
    onFinished: {
        history.cleanup()
        Qt.quit()
    }

    Shell { id: look }
    ClipboardModel {
        id: history
        onClosingChanged: if (closing) win.close()
    }

    function tr(text) { return look.tr(text) }

    readonly property var allItems: JSON.parse(history.items || "[]")
    readonly property string query: searchField.text.trim().toLowerCase()
    readonly property var filtered: allItems.filter(e =>
        query === "" || (e.preview || "").toLowerCase().includes(query)
    )

    function pick(index) {
        history.choose(index)
        if (!win.pinned)
            win.close()
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 14
        spacing: 10

        // Header: title, Clear history, Pin toggle
        RowLayout {
            Layout.fillWidth: true
            spacing: 6

            Text {
                text: win.tr("Clipboard")
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(15 * look.textScale)
                font.weight: Font.DemiBold
                Layout.fillWidth: true
            }

            Rectangle {
                Layout.preferredWidth: 28
                Layout.preferredHeight: 28
                radius: 14
                color: wipeArea.containsMouse ? look.alpha(look.raised, 0.9) : "transparent"
                IconImage {
                    anchors.centerIn: parent
                    name: "edit-clear-all-symbolic"
                    width: 15; height: 15
                    sourceSize: Qt.size(15, 15)
                    color: look.text
                }
                MouseArea {
                    id: wipeArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: history.wipe()
                }
                ToolTip.visible: wipeArea.containsMouse
                ToolTip.text: win.tr("Clear all")
                ToolTip.delay: 450
            }

            Rectangle {
                Layout.preferredWidth: 28
                Layout.preferredHeight: 28
                radius: 14
                color: win.pinned ? look.alpha(look.accent, 0.28)
                                  : (pinArea.containsMouse ? look.alpha(look.raised, 0.9) : "transparent")
                border.width: win.pinned ? 1 : 0
                border.color: look.alpha(look.accent, 0.7)
                IconImage {
                    anchors.centerIn: parent
                    name: "view-pin-symbolic"
                    width: 15; height: 15
                    sourceSize: Qt.size(15, 15)
                    color: win.pinned ? look.accent : look.text
                }
                MouseArea {
                    id: pinArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: win.pinned = !win.pinned
                }
                ToolTip.visible: pinArea.containsMouse
                ToolTip.text: win.pinned ? win.tr("Unpin popup") : win.tr("Keep popup open")
                ToolTip.delay: 450
            }
        }

        SettingsField {
            id: searchField
            Layout.fillWidth: true
            shell: look
            placeholderText: win.tr("Search…")
            onAccepted: {
                if (win.filtered.length > 0)
                    win.pick(win.filtered[0].index)
            }
            Component.onCompleted: forceActiveFocus()
        }

        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: 12
            color: look.alpha(look.panel, 0.72)
            border.width: 1
            border.color: look.alpha(look.border, 0.8)
            clip: true

            ListView {
                id: listView
                anchors.fill: parent
                anchors.margins: 8
                clip: true
                spacing: 8
                model: win.filtered
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Rectangle {
                    id: rowBox
                    required property var modelData
                    readonly property bool isImage: !!(modelData.picture && modelData.thumb && modelData.thumb !== "")
                    width: listView.width - 4
                    height: isImage ? 116 : Math.max(44, textLabel.implicitHeight + 20)
                    radius: 10
                    color: rowArea.containsMouse ? look.alpha(look.accent, 0.18) : look.alpha(look.raised, 0.65)
                    border.width: rowArea.containsMouse ? 1 : 1
                    border.color: rowArea.containsMouse ? look.alpha(look.accent, 0.65) : look.alpha(look.border, 0.5)

                    MouseArea {
                        id: rowArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: win.pick(rowBox.modelData.index)
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 8
                        anchors.topMargin: 8
                        anchors.bottomMargin: 8
                        spacing: 10

                        Rectangle {
                            visible: rowBox.isImage
                            Layout.preferredWidth: 164
                            Layout.preferredHeight: 100
                            radius: 8
                            color: look.alpha(look.bg, 0.6)
                            border.width: 1
                            border.color: look.alpha(look.border, 0.6)
                            clip: true

                            Image {
                                anchors.fill: parent
                                anchors.margins: 2
                                source: rowBox.isImage ? Qt.url(rowBox.modelData.thumb) : ""
                                fillMode: Image.PreserveAspectFit
                                asynchronous: true
                                smooth: true
                                mipmap: true
                            }
                        }

                        Text {
                            id: textLabel
                            Layout.fillWidth: true
                            text: rowBox.isImage ? win.tr("Image") : (rowBox.modelData.preview || "")
                            color: rowBox.isImage ? look.dim : look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                            wrapMode: Text.WrapAnywhere
                            elide: Text.ElideRight
                            maximumLineCount: 3
                        }

                        Rectangle {
                            Layout.preferredWidth: 26
                            Layout.preferredHeight: 26
                            Layout.alignment: Qt.AlignTop
                            radius: 13
                            opacity: rowArea.containsMouse || delArea.containsMouse ? 1 : 0.45
                            color: delArea.containsMouse ? "#BF616A" : "transparent"
                            IconImage {
                                anchors.centerIn: parent
                                name: "edit-delete-symbolic"
                                width: 14; height: 14
                                sourceSize: Qt.size(14, 14)
                                color: delArea.containsMouse ? "#ECEFF4" : look.dim
                            }
                            MouseArea {
                                id: delArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: history.forget(rowBox.modelData.index)
                            }
                            ToolTip.visible: delArea.containsMouse
                            ToolTip.text: win.tr("Forget this")
                            ToolTip.delay: 450
                        }
                    }
                }
            }

            Text {
                anchors.centerIn: parent
                visible: win.filtered.length === 0
                text: win.allItems.length === 0 ? win.tr("Nothing copied yet") : win.tr("No matches")
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
            }
        }
    }
}
