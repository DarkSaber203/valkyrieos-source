import Quickshell
import Quickshell.Services.SystemTray
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: bar
    required property var shellRoot

    anchors {
        top: true
        left: true
        right: true
    }
    implicitHeight: 38
    color: "transparent"

    Rectangle {
        anchors.fill: parent
        anchors.margins: 6
        anchors.bottomMargin: 0
        radius: 10
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.frostBorder

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 14
            anchors.rightMargin: 14
            spacing: 12

            // Left: Valkyrie Emblem + Workspace Pills
            RowLayout {
                spacing: 10

                Text {
                    text: "ᚹ"
                    color: Theme.ice
                    font.pixelSize: 16
                    font.bold: true
                    Behavior on color { ColorAnimation { duration: Theme.animMed } }
                }

                Text {
                    text: "ValkyrieOS"
                    color: Theme.glacier
                    font.family: Theme.fontSans
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }

                Rectangle {
                    width: 1
                    height: 14
                    color: Theme.frostBorder
                }

                RowLayout {
                    spacing: 4
                    Repeater {
                        model: [1, 2, 3, 4]
                        delegate: Rectangle {
                            required property int modelData
                            readonly property bool active: bar.shellRoot.activeWorkspace === modelData
                            width: active ? 26 : 20
                            height: 20
                            radius: 10
                            color: active ? Theme.ice : "#332E3440"
                            border.width: 1
                            border.color: active ? Theme.aurora : Theme.frostBorder

                            Behavior on width        { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutCubic } }
                            Behavior on color        { ColorAnimation { duration: Theme.animFast } }
                            Behavior on border.color { ColorAnimation { duration: Theme.animFast } }

                            Text {
                                anchors.centerIn: parent
                                text: modelData
                                color: active ? Theme.obsidianSolid : Theme.slateText
                                font.family: Theme.fontMono
                                font.pixelSize: 11
                                font.bold: active
                                Behavior on color { ColorAnimation { duration: Theme.animFast } }
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: bar.shellRoot.activeWorkspace = modelData
                            }
                        }
                    }
                }
            }

            Item { Layout.fillWidth: true }

            // Center: Clock
            Text {
                id: clockText
                color: Theme.glacier
                font.family: Theme.fontSans
                font.pixelSize: 12
                font.weight: Font.Medium
                text: Qt.formatDateTime(new Date(), "ddd MMM d  h:mm AP")

                Timer {
                    interval: 10000
                    running: true
                    repeat: true
                    onTriggered: clockText.text = Qt.formatDateTime(new Date(), "ddd MMM d  h:mm AP")
                }
            }

            Item { Layout.fillWidth: true }

            // Right: Interactive System Tray + Telemetry + Game Mode + HUD Toggle
            RowLayout {
                spacing: 8

                // Native StatusNotifier System Tray
                Rectangle {
                    visible: SystemTray.items.values.length > 0
                    height: 24
                    width: trayRow.implicitWidth + 14
                    radius: 12
                    color: Theme.fjord
                    border.width: 1
                    border.color: Theme.frostBorder

                    RowLayout {
                        id: trayRow
                        anchors.centerIn: parent
                        spacing: 8

                        Repeater {
                            model: SystemTray.items
                            delegate: Item {
                                required property SystemTrayItem modelData
                                width: 18
                                height: 18

                                Image {
                                    anchors.centerIn: parent
                                    width: 16
                                    height: 16
                                    source: modelData.icon
                                    fillMode: Image.PreserveAspectFit
                                    smooth: true
                                    scale: trayMa.containsMouse ? 1.16 : 1.0
                                    Behavior on scale { NumberAnimation { duration: Theme.animFast; easing.type: Easing.OutBack } }
                                }

                                MouseArea {
                                    id: trayMa
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: mouse => {
                                        if (mouse.button === Qt.LeftButton) {
                                            modelData.activate()
                                        } else if (mouse.button === Qt.MiddleButton) {
                                            modelData.secondaryActivate()
                                        } else if (mouse.button === Qt.RightButton) {
                                            const pos = mapToItem(null, 0, height + 6)
                                            modelData.display(bar, pos.x, pos.y)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Battery & Screen Time Pill
                Rectangle {
                    height: 22
                    width: batRow.implicitWidth + 16
                    radius: 11
                    color: Theme.fjord
                    border.width: 1
                    border.color: Theme.frostBorder

                    RowLayout {
                        id: batRow
                        anchors.centerIn: parent
                        spacing: 8
                        Text {
                            visible: bar.shellRoot.batPercent >= 0
                            text: (bar.shellRoot.batStatus === "Charging" ? " " : " ") + bar.shellRoot.batPercent + "%"
                            color: bar.shellRoot.batPercent <= 20 ? Theme.crimson : Theme.aurora
                            font.family: Theme.fontMono
                            font.pixelSize: 11
                        }
                        Text {
                            text: "⏱ " + bar.shellRoot.screenTime
                            color: Theme.slateText
                            font.family: Theme.fontMono
                            font.pixelSize: 11
                        }
                    }
                }

                Rectangle {
                    height: 22
                    width: telemetryRow.implicitWidth + 16
                    radius: 11
                    color: Theme.fjord
                    border.width: 1
                    border.color: Theme.frostBorder

                    RowLayout {
                        id: telemetryRow
                        anchors.centerIn: parent
                        spacing: 10
                        Text {
                            text: "CPU " + bar.shellRoot.cpuPercent + "%"
                            color: Theme.glacier
                            font.family: Theme.fontMono
                            font.pixelSize: 11
                        }
                        Text {
                            text: "GPU " + bar.shellRoot.gpuTemp + "°C"
                            color: Theme.ice
                            font.family: Theme.fontMono
                            font.pixelSize: 11
                            Behavior on color { ColorAnimation { duration: Theme.animMed } }
                        }
                        Text {
                            text: "RAM " + bar.shellRoot.ramUsed
                            color: Theme.slateText
                            font.family: Theme.fontMono
                            font.pixelSize: 11
                        }
                    }
                }

                Rectangle {
                    height: 22
                    width: gmRow.implicitWidth + 16
                    radius: 11
                    color: bar.shellRoot.gameMode ? "#44EBCB8B" : Theme.fjord
                    border.width: 1
                    border.color: bar.shellRoot.gameMode ? Theme.amber : Theme.frostBorder

                    Behavior on color        { ColorAnimation { duration: Theme.animFast } }
                    Behavior on border.color { ColorAnimation { duration: Theme.animFast } }

                    RowLayout {
                        id: gmRow
                        anchors.centerIn: parent
                        spacing: 6
                        Rectangle {
                            width: 7
                            height: 7
                            radius: 4
                            color: bar.shellRoot.gameMode ? Theme.amber : Theme.slateText
                            Behavior on color { ColorAnimation { duration: Theme.animFast } }
                        }
                        Text {
                            text: "Game Mode"
                            color: bar.shellRoot.gameMode ? Theme.amber : Theme.slateText
                            font.family: Theme.fontSans
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                            Behavior on color { ColorAnimation { duration: Theme.animFast } }
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: bar.shellRoot.toggleGameMode()
                    }
                }

                Rectangle {
                    height: 22
                    width: 28
                    radius: 11
                    color: bar.shellRoot.hudVisible ? "#3388C0D0" : Theme.fjord
                    border.width: 1
                    border.color: bar.shellRoot.hudVisible ? Theme.ice : Theme.frostBorder

                    Behavior on color        { ColorAnimation { duration: Theme.animFast } }
                    Behavior on border.color { ColorAnimation { duration: Theme.animFast } }

                    Text {
                        anchors.centerIn: parent
                        text: "⌘"
                        color: bar.shellRoot.hudVisible ? Theme.ice : Theme.slateText
                        font.pixelSize: 12
                        Behavior on color { ColorAnimation { duration: Theme.animFast } }
                    }

                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: bar.shellRoot.hudVisible = !bar.shellRoot.hudVisible
                    }
                }
            }
        }
    }
}
