import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: desktop
    required property var shellRoot

    anchors {
        top: true
        left: true
        right: true
        bottom: true
    }
    margins {
        top: 46
        bottom: 76
    }
    WlrLayershell.layer: WlrLayer.Bottom
    color: "transparent"

    property var desktopItems: []
    property var glanceItem: null
    property bool glanceOpen: false

    Process {
        id: deskProc
        command: ["python3", desktop.shellRoot.shellDir + "/scripts/fs-browse.py", "~/Desktop"]
        running: true
        stdout: SplitParser {
            onRead: data => {
                try {
                    const parsed = JSON.parse(data)
                    desktop.desktopItems = parsed.entries || []
                } catch (e) {}
            }
        }
    }

    Timer {
        interval: 8000
        running: true
        repeat: true
        onTriggered: deskProc.running = true
    }

    GridLayout {
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.margins: 24
        columns: 1
        rowSpacing: 14

        Repeater {
            model: desktop.desktopItems
            delegate: Rectangle {
                required property var modelData
                width: 84
                height: 82
                radius: 12
                color: dma.containsMouse ? "#55161A22" : "transparent"
                border.width: dma.containsMouse ? 1 : 0
                border.color: Theme.ice
                scale: dma.pressed ? 0.94 : (dma.containsMouse ? 1.05 : 1.0)

                Behavior on scale { NumberAnimation { duration: Theme.animFast; easing.type: Easing.OutCubic } }
                Behavior on color { ColorAnimation { duration: Theme.animFast } }

                ColumnLayout {
                    anchors.centerIn: parent
                    spacing: 6
                    Text {
                        Layout.alignment: Qt.AlignHCenter
                        text: modelData.isDir ? "" : ""
                        color: modelData.isDir ? Theme.ice : Theme.glacier
                        font.family: Theme.fontMono
                        font.pixelSize: 28
                    }
                    Text {
                        Layout.alignment: Qt.AlignHCenter
                        width: 76
                        text: modelData.name
                        color: Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 11
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignHCenter
                    }
                }

                MouseArea {
                    id: dma
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        if (modelData.isDir) {
                            desktop.glanceItem = modelData
                            desktop.glanceOpen = true
                        } else {
                            desktop.shellRoot.launchApp("xdg-open '" + modelData.path + "'")
                        }
                    }
                }
            }
        }
    }

    // Smooth pop-in Folder Glance Popover
    Rectangle {
        id: glanceCard
        visible: opacity > 0.01
        opacity: (desktop.glanceOpen && desktop.glanceItem !== null) ? 1.0 : 0.0
        scale:   (desktop.glanceOpen && desktop.glanceItem !== null) ? 1.0 : 0.92
        transformOrigin: Item.TopLeft

        Behavior on opacity { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutCubic } }
        Behavior on scale   { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutBack } }

        anchors.left: parent.left
        anchors.top: parent.top
        anchors.leftMargin: 128
        anchors.topMargin: 24
        width: 280
        height: Math.min(300, 96 + ((desktop.glanceItem?.preview?.length || 0) * 28))
        radius: 16
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.ice

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 14
            spacing: 8

            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: "  " + (desktop.glanceItem ? desktop.glanceItem.name : "")
                    color: Theme.ice
                    font.family: Theme.fontSans
                    font.pixelSize: 13
                    font.bold: true
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
                Text {
                    text: "✕"
                    color: Theme.slateText
                    font.pixelSize: 12
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: desktop.glanceOpen = false
                    }
                }
            }

            Text {
                text: (desktop.glanceItem ? desktop.glanceItem.itemCount : 0) + " items inside"
                color: Theme.slateText
                font.family: Theme.fontMono
                font.pixelSize: 10
            }

            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 4
                model: desktop.glanceItem ? desktop.glanceItem.preview : []
                delegate: Rectangle {
                    required property string modelData
                    width: ListView.view.width
                    height: 24
                    radius: 6
                    color: gma.containsMouse ? Theme.fjordLight : Theme.fjord
                    Behavior on color { ColorAnimation { duration: Theme.animFast } }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.left: parent.left
                        anchors.leftMargin: 8
                        text: modelData
                        color: Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 11
                        elide: Text.ElideRight
                        width: parent.width - 16
                    }
                    MouseArea {
                        id: gma
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            desktop.shellRoot.launchApp("xdg-open '" + desktop.glanceItem.path + "/" + modelData + "'")
                        }
                    }
                }
            }

            Rectangle {
                Layout.fillWidth: true
                height: 30
                radius: 8
                color: Theme.ice
                Text {
                    anchors.centerIn: parent
                    text: "Open in Valkyrie Files"
                    color: Theme.obsidianSolid
                    font.family: Theme.fontSans
                    font.pixelSize: 11
                    font.bold: true
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        desktop.glanceOpen = false
                        desktop.shellRoot.openFilesAt(desktop.glanceItem.path)
                    }
                }
            }
        }
    }
}
