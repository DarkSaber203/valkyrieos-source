import Quickshell
import Quickshell.Io
import Quickshell.Services.Notifications
import QtQuick
import QtQuick.Layouts

PanelWindow {
    id: notifWin

    anchors {
        top: true
        right: true
    }
    margins {
        top: 52
        right: 288
    }
    implicitWidth: 320
    implicitHeight: Math.max(1, notifList.implicitHeight + 12)
    color: "transparent"
    visible: notifModel.count > 0

    ListModel {
        id: notifModel
    }

    Process {
        id: notifSound
        command: ["pw-play", "/usr/share/sounds/valkyrieos/stereo/message-new-instant.wav"]
    }

    NotificationServer {
        onNotification: notification => {
            notification.tracked = true
            notifModel.insert(0, {
                appName: notification.appName || "ValkyrieOS",
                summary: notification.summary || "",
                body: notification.body || ""
            })
            if (notifModel.count > 4) {
                notifModel.remove(4)
            }
            expireTimer.restart()
            notifSound.running = true
        }
    }

    Timer {
        id: expireTimer
        interval: 5000
        repeat: false
        onTriggered: {
            if (notifModel.count > 0) {
                notifModel.remove(notifModel.count - 1)
                if (notifModel.count > 0) restart()
            }
        }
    }

    ColumnLayout {
        id: notifList
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        spacing: 8

        Repeater {
            model: notifModel
            delegate: Rectangle {
                required property string appName
                required property string summary
                required property string body
                required property int index

                Layout.fillWidth: true
                implicitHeight: col.implicitHeight + 20
                radius: 12
                color: Theme.obsidian
                border.width: 1
                border.color: Theme.ice

                ColumnLayout {
                    id: col
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 4

                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            text: appName.toUpperCase()
                            color: Theme.ice
                            font.family: Theme.fontMono
                            font.pixelSize: 10
                            font.bold: true
                        }
                        Item { Layout.fillWidth: true }
                        Text {
                            text: "✕"
                            color: Theme.slateText
                            font.pixelSize: 11
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: notifModel.remove(index)
                            }
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        text: summary
                        color: Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 12
                        font.bold: true
                        wrapMode: Text.Wrap
                        visible: summary.length > 0
                    }

                    Text {
                        Layout.fillWidth: true
                        text: body
                        color: Theme.slateText
                        font.family: Theme.fontSans
                        font.pixelSize: 11
                        wrapMode: Text.Wrap
                        visible: body.length > 0
                    }
                }
            }
        }
    }
}
