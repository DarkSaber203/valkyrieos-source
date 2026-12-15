import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: osd
    property string osdLabel: "VOLUME"
    property string osdIcon: ""
    property real osdValue: 0.5

    anchors {
        bottom: true
    }
    margins {
        bottom: 84
    }
    implicitWidth: 240
    implicitHeight: 46
    color: "transparent"
    visible: false

    function showOsd(kind, val) {
        if (kind === "vol") {
            osdIcon = val <= 0 ? "" : ""
            osdLabel = "VOLUME"
        } else {
            osdIcon = ""
            osdLabel = "BRIGHTNESS"
        }
        osdValue = Math.max(0, Math.min(1, val))
        osd.visible = true
        if (kind === "vol") volSound.running = true
        hideTimer.restart()
    }

    Process {
        id: volSound
        command: ["pw-play", "/usr/share/sounds/valkyrieos/stereo/audio-volume-change.wav"]
    }

    Timer {
        id: hideTimer
        interval: 1800
        onTriggered: osd.visible = false
    }

    Rectangle {
        anchors.fill: parent
        radius: 14
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.ice

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 14
            anchors.rightMargin: 14
            spacing: 10

            Text {
                text: osd.osdIcon
                color: Theme.ice
                font.family: Theme.fontMono
                font.pixelSize: 15
            }

            Rectangle {
                Layout.fillWidth: true
                height: 6
                radius: 3
                color: "#332E3440"
                Rectangle {
                    width: parent.width * osd.osdValue
                    Behavior on width { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }
                    height: parent.height
                    radius: 3
                    color: Theme.ice
                }
            }

            Text {
                text: Math.round(osd.osdValue * 100) + "%"
                color: Theme.glacier
                font.family: Theme.fontMono
                font.pixelSize: 11
                font.bold: true
            }
        }
    }
}
