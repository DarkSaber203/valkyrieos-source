import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

PanelWindow {
    id: filesWin
    required property var shellRoot

    anchors {
        top: true
    }
    margins {
        top: 90
    }
    implicitWidth: 820
    implicitHeight: 520
    color: "transparent"

    property string currentPath: "~"
    property var entries: []
    property var selectedEntry: null

    function navigate(path) {
        currentPath = path
        selectedEntry = null
        fsProc.running = true
    }

    function mountNetwork(uri) {
        if (!uri || uri.trim() === "") return
        mountProc.targetUri = uri.trim()
        mountProc.running = true
    }

    onVisibleChanged: {
        if (visible) fsProc.running = true
    }

    Process {
        id: fsProc
        command: ["python3", filesWin.shellRoot.shellDir + "/scripts/fs-browse.py", filesWin.currentPath]
        stdout: SplitParser {
            onRead: data => {
                try {
                    const parsed = JSON.parse(data)
                    filesWin.currentPath = parsed.cwd || filesWin.currentPath
                    filesWin.entries = parsed.entries || []
                } catch (e) {}
            }
        }
    }

    Process {
        id: mountProc
        property string targetUri: ""
        command: ["bash", "-c", "gio mount '" + targetUri + "' && notify-send 'Valkyrie Files' 'Mounted " + targetUri + "'"]
        onExited: (code, status) => {
            if (code === 0) filesWin.navigate("/run/user/" + Quickshell.env("UID") + "/gvfs")
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: 18
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.frostBorder

        opacity: filesWin.visible ? 1.0 : 0.0
        scale:   filesWin.visible ? 1.0 : 0.95
        Behavior on opacity { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutCubic } }
        Behavior on scale   { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutBack } }

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            // Titlebar + Network Share Mount Bar
            Rectangle {
                Layout.fillWidth: true
                height: 48
                color: "transparent"

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    spacing: 10

                    Text {
                        text: "  Valkyrie Files"
                        color: Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 13
                        font.bold: true
                    }

                    Rectangle {
                        height: 24; width: 24; radius: 6; color: Theme.fjord
                        Text { anchors.centerIn: parent; text: "↑"; color: Theme.ice; font.pixelSize: 12 }
                        MouseArea {
                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                            onClicked: filesWin.navigate(filesWin.currentPath + "/..")
                        }
                    }

                    Text {
                        text: filesWin.currentPath
                        color: Theme.slateText
                        font.family: Theme.fontMono
                        font.pixelSize: 11
                        Layout.fillWidth: true
                        elide: Text.ElideMiddle
                    }

                    // Network Share Quick Connect (smb:// or sftp://)
                    Rectangle {
                        width: 220; height: 28; radius: 8
                        color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                        TextField {
                            id: netUriField
                            anchors.fill: parent
                            anchors.leftMargin: 8; anchors.rightMargin: 8
                            placeholderText: "smb://server/share or sftp://..."
                            placeholderTextColor: Theme.slateText
                            color: Theme.glacier
                            font.family: Theme.fontMono
                            font.pixelSize: 10
                            background: Item {}
                            Keys.onReturnPressed: filesWin.mountNetwork(netUriField.text)
                        }
                    }

                    Text {
                        text: "✕"
                        color: Theme.slateText
                        font.pixelSize: 13
                        MouseArea {
                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                            onClicked: filesWin.shellRoot.filesVisible = false
                        }
                    }
                }
            }

            Rectangle { Layout.fillWidth: true; height: 1; color: Theme.frostBorder }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // Left Sidebar (with Network Shares!)
                Rectangle {
                    Layout.fillHeight: true
                    width: 165
                    color: "#66161A22"

                    ColumnLayout {
                        anchors.top: parent.top
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.margins: 10
                        spacing: 4

                        Repeater {
                            model: [
                                { label: "Home",           icon: "", path: "~" },
                                { label: "Desktop",        icon: "", path: "~/Desktop" },
                                { label: "Downloads",      icon: "", path: "~/Downloads" },
                                { label: "Replays",        icon: "", path: "~/Videos/Valkyrie-Replays" },
                                { label: "Network Shares", icon: "", path: "/run/user/" + (Quickshell.env("UID") || "1000") + "/gvfs" },
                                { label: "Root /",         icon: "", path: "/" }
                            ]
                            delegate: Rectangle {
                                required property var modelData
                                Layout.fillWidth: true
                                height: 32
                                radius: 8
                                color: pma.containsMouse ? "#3388C0D0" : "transparent"
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    spacing: 8
                                    Text { text: modelData.icon; color: Theme.ice; font.family: Theme.fontMono; font.pixelSize: 12 }
                                    Text { text: modelData.label; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 12 }
                                }
                                MouseArea {
                                    id: pma
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: filesWin.navigate(modelData.path)
                                }
                            }
                        }
                    }
                }

                Rectangle { Layout.fillHeight: true; width: 1; color: Theme.frostBorder }

                ListView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 4
                    anchors.margins: 10
                    model: filesWin.entries

                    delegate: Rectangle {
                        required property var modelData
                        width: ListView.view.width - 16
                        x: 8
                        height: 36
                        radius: 8
                        color: filesWin.selectedEntry?.path === modelData.path ? "#3388C0D0" : (fma.containsMouse ? Theme.fjord : "transparent")

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 10
                            spacing: 10
                            Text {
                                text: modelData.isDir ? "" : ""
                                color: modelData.isDir ? Theme.ice : Theme.glacier
                                font.family: Theme.fontMono
                                font.pixelSize: 14
                            }
                            Text {
                                text: modelData.name
                                color: Theme.glacier
                                font.family: Theme.fontSans
                                font.pixelSize: 12
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                            }
                            Text {
                                text: modelData.isDir ? (modelData.itemCount + " items") : modelData.mtime
                                color: Theme.slateText
                                font.family: Theme.fontMono
                                font.pixelSize: 10
                            }
                        }

                        MouseArea {
                            id: fma
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: filesWin.selectedEntry = modelData
                            onDoubleClicked: {
                                if (modelData.isDir) {
                                    filesWin.navigate(modelData.path)
                                } else {
                                    filesWin.shellRoot.launchApp("xdg-open '" + modelData.path + "'")
                                }
                            }
                        }
                    }
                }

                Rectangle { Layout.fillHeight: true; width: 1; color: Theme.frostBorder }

                // Right Glance Inspector
                Rectangle {
                    Layout.fillHeight: true
                    width: 220
                    color: "#44161A22"

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 10

                        Text {
                            text: "GLANCE INSPECTOR"
                            color: Theme.slateText
                            font.family: Theme.fontMono
                            font.pixelSize: 10
                            font.bold: true
                        }

                        Text {
                            visible: filesWin.selectedEntry === null
                            text: "Select a file or folder to peek inside, or enter smb:// / sftp:// above to mount a network share."
                            color: Theme.slateText
                            font.family: Theme.fontSans
                            font.pixelSize: 11
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                        }

                        ColumnLayout {
                            visible: filesWin.selectedEntry !== null
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            spacing: 8

                            Text {
                                text: filesWin.selectedEntry ? (filesWin.selectedEntry.isDir ? "" : "") : ""
                                color: Theme.ice
                                font.family: Theme.fontMono
                                font.pixelSize: 32
                            }
                            Text {
                                text: filesWin.selectedEntry ? filesWin.selectedEntry.name : ""
                                color: Theme.glacier
                                font.family: Theme.fontSans
                                font.pixelSize: 13
                                font.bold: true
                                wrapMode: Text.Wrap
                                Layout.fillWidth: true
                            }
                            Text {
                                text: filesWin.selectedEntry ? ("Modified: " + filesWin.selectedEntry.mtime) : ""
                                color: Theme.slateText
                                font.family: Theme.fontMono
                                font.pixelSize: 10
                            }
                            Text {
                                visible: filesWin.selectedEntry?.isDir === true
                                text: "Contents Preview:"
                                color: Theme.ice
                                font.family: Theme.fontMono
                                font.pixelSize: 10
                            }
                            Repeater {
                                model: filesWin.selectedEntry?.preview || []
                                delegate: Text {
                                    required property string modelData
                                    text: "• " + modelData
                                    color: Theme.glacier
                                    font.family: Theme.fontSans
                                    font.pixelSize: 11
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
