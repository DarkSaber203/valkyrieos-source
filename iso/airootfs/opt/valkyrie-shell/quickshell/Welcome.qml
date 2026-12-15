import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: welcome
    required property var shellRoot

    anchors {
        top: true
    }
    margins {
        top: 150
    }
    implicitWidth: 500
    implicitHeight: 356
    color: "transparent"

    function dismiss() {
        doneProc.running = true
        shellRoot.welcomeVisible = false
    }

    Process {
        id: doneProc
        command: ["bash", "-c", "mkdir -p ~/.config && touch ~/.config/valkyrie-welcomed"]
    }

    Rectangle {
        anchors.fill: parent
        radius: 18
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.ice

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 24
            spacing: 12

            Text {
                text: "ᚹ  Welcome to ValkyrieOS"
                color: Theme.glacier
                font.family: Theme.fontSans
                font.pixelSize: 20
                font.bold: true
            }

            Text {
                Layout.fillWidth: true
                text: "Your standalone Wayland Nordic desktop on Odin WM & the CachyOS kernel is ready:"
                color: Theme.slateText
                font.family: Theme.fontSans
                font.pixelSize: 12
                wrapMode: Text.Wrap
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10

                Rectangle {
                    Layout.fillWidth: true
                    height: 38
                    radius: 8
                    color: Theme.fjord
                    border.width: 1
                    border.color: Theme.frostBorder
                    Text {
                        anchors.centerIn: parent
                        text: "Enable Flathub"
                        color: Theme.ice
                        font.family: Theme.fontSans
                        font.pixelSize: 12
                        font.bold: true
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: welcome.shellRoot.launchApp("valkyrie-terminal -- bash -c 'flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo && read -p \"Done. Press Enter...\"'")
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    height: 38
                    radius: 8
                    color: Theme.fjord
                    border.width: 1
                    border.color: Theme.frostBorder
                    Text {
                        anchors.centerIn: parent
                        text: "Install yay (AUR)"
                        color: Theme.amber
                        font.family: Theme.fontSans
                        font.pixelSize: 12
                        font.bold: true
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: welcome.shellRoot.launchApp("valkyrie-terminal -- bash -c 'sudo pacman -S --needed base-devel git yay && read -p \"Done. Press Enter...\"'")
                    }
                }
            }

            Rectangle {
                Layout.fillWidth: true
                height: 38
                radius: 8
                color: Theme.fjord
                border.width: 1
                border.color: Theme.frostBorder
                Text {
                    anchors.centerIn: parent
                    text: "Setup Secure Boot (sbctl)"
                    color: Theme.aurora
                    font.family: Theme.fontSans
                    font.pixelSize: 12
                    font.bold: true
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: welcome.shellRoot.launchApp("valkyrie-terminal -- bash -c 'valkyrie-secureboot; read -p \"Press Enter to close...\"'")
                }
            }

            Rectangle {
                Layout.fillWidth: true
                height: 38
                radius: 8
                color: Theme.fjord
                border.width: 1
                border.color: Theme.frostBorder
                Text {
                    anchors.centerIn: parent
                    text: "Enroll Fingerprint (fprintd)"
                    color: Theme.ice
                    font.family: Theme.fontSans
                    font.pixelSize: 12
                    font.bold: true
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: welcome.shellRoot.launchApp("valkyrie-terminal -- bash -c 'valkyrie-fingerprint; read -p \"Press Enter to close...\"'")
                }
            }

            Item { Layout.fillHeight: true }

            Rectangle {
                Layout.fillWidth: true
                height: 38
                radius: 8
                color: Theme.ice
                Text {
                    anchors.centerIn: parent
                    text: "Get Started"
                    color: Theme.obsidianSolid
                    font.family: Theme.fontSans
                    font.pixelSize: 12
                    font.bold: true
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: welcome.dismiss()
                }
            }
        }
    }
}
