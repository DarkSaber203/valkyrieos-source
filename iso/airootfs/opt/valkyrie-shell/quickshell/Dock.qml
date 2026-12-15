import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: dock
    required property var shellRoot
    property bool isLiveIso: false

    Process {
        command: ["test", "-d", "/run/archiso/bootmnt"]
        running: true
        onExited: (code, status) => {
            dock.isLiveIso = (code === 0)
        }
    }

    anchors {
        bottom: true
    }
    implicitWidth: dockFrame.implicitWidth + 28
    implicitHeight: 76
    color: "transparent"

    readonly property var baseApps: [
        { name: "Terminal",       icon: "", cmd: "valkyrie-terminal" },
        { name: "Valkyrie Files", icon: "", cmd: "valkyrie-files" },
        { name: "Valkyrie Store", icon: "", cmd: "__store__" },
        { name: "Browser",        icon: "󰈹", cmd: "firefox" },
        { name: "Steam",          icon: "", cmd: "steam" },
        { name: "Settings",       icon: "", cmd: "__settings__" },
        { name: "HUD",            icon: "󰚗", cmd: "__hud__" }
    ]

    readonly property var apps: isLiveIso
        ? baseApps.concat([{ name: "Install ValkyrieOS", icon: "󰣇", cmd: "sudo calamares" }])
        : baseApps

    Rectangle {
        id: dockFrame
        anchors.centerIn: parent
        anchors.bottomMargin: 8
        implicitWidth: dockRow.implicitWidth + 24
        height: 54
        radius: 16
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.frostBorder

        RowLayout {
            id: dockRow
            anchors.centerIn: parent
            spacing: 12

            Repeater {
                model: dock.apps
                delegate: Item {
                    required property var modelData
                    width: 40
                    height: 44

                    Rectangle {
                        id: iconTile
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.top: parent.top
                        width: 36
                        height: 36
                        radius: 10
                        color: ma.containsMouse ? Theme.fjordLight : Theme.fjord
                        border.width: 1
                        border.color: ma.containsMouse ? Theme.ice : (modelData.name === "Install ValkyrieOS" ? Theme.amber : Theme.frostBorder)

                        scale: ma.pressed ? 0.92 : (ma.containsMouse ? 1.18 : 1.0)
                        y: ma.containsMouse ? -4 : 0

                        Behavior on scale { NumberAnimation { duration: 190; easing.type: Easing.OutBack } }
                        Behavior on y     { NumberAnimation { duration: 190; easing.type: Easing.OutCubic } }
                        Behavior on color { ColorAnimation { duration: Theme.animFast } }
                        Behavior on border.color { ColorAnimation { duration: Theme.animFast } }

                        Text {
                            anchors.centerIn: parent
                            text: modelData.icon
                            color: ma.containsMouse ? Theme.ice : (modelData.name === "Install ValkyrieOS" ? Theme.amber : Theme.glacier)
                            font.family: Theme.fontMono
                            font.pixelSize: 17
                            Behavior on color { ColorAnimation { duration: Theme.animFast } }
                        }

                        MouseArea {
                            id: ma
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (modelData.cmd === "__hud__") {
                                    dock.shellRoot.hudVisible = !dock.shellRoot.hudVisible
                                } else if (modelData.cmd === "__store__") {
                                    dock.shellRoot.storeVisible = !dock.shellRoot.storeVisible
                                } else if (modelData.cmd === "__settings__") {
                                    dock.shellRoot.settingsVisible = !dock.shellRoot.settingsVisible
                                } else {
                                    dock.shellRoot.launchApp(modelData.cmd)
                                }
                            }
                        }
                    }

                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        width: isOpen ? 6 : 0
                        height: 4
                        radius: 2
                        color: Theme.ice
                        readonly property bool isOpen: (modelData.cmd === "__store__" && dock.shellRoot.storeVisible)
                                                    || (modelData.cmd === "__settings__" && dock.shellRoot.settingsVisible)
                                                    || (modelData.cmd === "__hud__" && dock.shellRoot.hudVisible)
                        Behavior on width { NumberAnimation { duration: Theme.animFast; easing.type: Easing.OutCubic } }
                    }
                }
            }
        }
    }
}
