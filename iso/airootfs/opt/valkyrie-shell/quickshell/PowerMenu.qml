import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: power
    required property var shellRoot

    anchors {
        top: true
    }
    margins {
        top: 220
    }
    implicitWidth: 420
    implicitHeight: 140
    color: "transparent"

    Process {
        id: logoutSound
        command: ["pw-play", "/usr/share/sounds/valkyrieos/stereo/desktop-logout.wav"]
    }

    readonly property var actions: [
        { label: "Lock",     icon: "", cmd: "__lock__" },
        { label: "Suspend",  icon: "", cmd: "systemctl suspend" },
        { label: "Reboot",   icon: "", cmd: "systemctl reboot" },
        { label: "Shutdown", icon: "", cmd: "systemctl poweroff" }
    ]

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

        RowLayout {
            anchors.centerIn: parent
            spacing: 14

            Repeater {
                model: power.actions
                delegate: Rectangle {
                    required property var modelData
                    width: 84
                    height: 92
                    radius: 12
                    color: pma.containsMouse ? Theme.fjordLight : Theme.fjord
                    border.width: 1
                    border.color: pma.containsMouse ? Theme.ice : Theme.frostBorder

                    ColumnLayout {
                        anchors.centerIn: parent
                        spacing: 8
                        Text {
                            Layout.alignment: Qt.AlignHCenter
                            text: modelData.icon
                            color: pma.containsMouse ? Theme.ice : Theme.glacier
                            font.family: Theme.fontMono
                            font.pixelSize: 22
                        }
                        Text {
                            Layout.alignment: Qt.AlignHCenter
                            text: modelData.label
                            color: Theme.slateText
                            font.family: Theme.fontSans
                            font.pixelSize: 11
                        }
                    }

                    MouseArea {
                        id: pma
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            power.shellRoot.powerVisible = false
                            if (modelData.cmd === "__lock__") {
                                power.shellRoot.lockScreen()
                            } else {
                                logoutSound.running = true
                                power.shellRoot.launchApp(modelData.cmd)
                            }
                        }
                    }
                }
            }
        }
    }
}
