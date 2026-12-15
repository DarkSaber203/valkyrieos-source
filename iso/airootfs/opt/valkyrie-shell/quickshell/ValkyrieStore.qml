import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: storeWin
    required property var shellRoot

    anchors {
        top: true
    }
    margins {
        top: 80
    }
    implicitWidth: 760
    implicitHeight: 500
    color: "transparent"

    property string activeCat: "All"
    property var catalog: []

    readonly property var filteredCatalog: activeCat === "All"
        ? catalog
        : catalog.filter(a => a.cat === activeCat)

    onVisibleChanged: {
        if (visible) storeProc.running = true
    }

    Process {
        id: storeProc
        command: ["python3", storeWin.shellRoot.shellDir + "/scripts/store-backend.py"]
        stdout: SplitParser {
            onRead: data => {
                try {
                    storeWin.catalog = JSON.parse(data)
                } catch (e) {}
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        opacity: parent.visible ? 1.0 : 0.0
        scale: parent.visible ? 1.0 : 0.95
        Behavior on opacity { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutCubic } }
        Behavior on scale { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutBack } }
        radius: 18
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.frostBorder

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 14

            // Header + Category Tabs
            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                Text {
                    text: "ᚹ  Valkyrie Store"
                    color: Theme.glacier
                    font.family: Theme.fontSans
                    font.pixelSize: 16
                    font.bold: true
                }

                Item { Layout.fillWidth: true }

                RowLayout {
                    spacing: 6
                    Repeater {
                        model: ["All", "Gaming", "Daily", "System"]
                        delegate: Rectangle {
                            required property string modelData
                            height: 26
                            width: catTxt.implicitWidth + 20
                            radius: 13
                            color: storeWin.activeCat === modelData ? Theme.ice : Theme.fjord
                            border.width: 1
                            border.color: storeWin.activeCat === modelData ? Theme.ice : Theme.frostBorder
                            Text {
                                id: catTxt
                                anchors.centerIn: parent
                                text: modelData
                                color: storeWin.activeCat === modelData ? Theme.obsidianSolid : Theme.glacier
                                font.family: Theme.fontSans
                                font.pixelSize: 11
                                font.bold: true
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: storeWin.activeCat = modelData
                            }
                        }
                    }
                }

                Text {
                    text: "✕"
                    color: Theme.slateText
                    font.pixelSize: 14
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: storeWin.shellRoot.storeVisible = false
                    }
                }
            }

            // App Cards Grid
            GridView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                cellWidth: 238
                cellHeight: 132
                model: storeWin.filteredCatalog

                delegate: Rectangle {
                    required property var modelData
                    width: 226
                    height: 120
                    radius: 14
                    color: Theme.fjord
                    border.width: 1
                    border.color: modelData.installed ? Theme.aurora : Theme.frostBorder

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                text: modelData.name
                                color: Theme.glacier
                                font.family: Theme.fontSans
                                font.pixelSize: 13
                                font.bold: true
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                            Rectangle {
                                height: 18
                                width: srcTxt.implicitWidth + 10
                                radius: 9
                                color: "#332E3440"
                                Text {
                                    id: srcTxt
                                    anchors.centerIn: parent
                                    text: modelData.source
                                    color: Theme.slateText
                                    font.family: Theme.fontMono
                                    font.pixelSize: 9
                                }
                            }
                        }

                        Text {
                            text: modelData.desc
                            color: Theme.slateText
                            font.family: Theme.fontSans
                            font.pixelSize: 11
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            height: 28
                            radius: 8
                            color: modelData.installed ? "#338FBCBB" : Theme.ice
                            Text {
                                anchors.centerIn: parent
                                text: modelData.installed ? "Installed ✓" : "Install"
                                color: modelData.installed ? Theme.aurora : Theme.obsidianSolid
                                font.family: Theme.fontSans
                                font.pixelSize: 11
                                font.bold: true
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (!modelData.installed) {
                                        const cmd = modelData.source === "pacman"
                                            ? "sudo pacman -S --noconfirm " + modelData.pkg
                                            : "flatpak install -y flathub " + modelData.pkg
                                        storeWin.shellRoot.launchApp("valkyrie-terminal -- bash -c '" + cmd + " && read -p \"Installed. Press Enter...\"'")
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
