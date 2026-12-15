import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import Quickshell.Services.Pam
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

WlSessionLock {
    id: lock
    locked: false

    onLockedChanged: {
        if (locked) {
            authError = ""
            pam.start()
        }
    }

    PamContext {
        id: pam
        config: "valkyrie-lock"
        onPamMessage: {
            if (responseRequired) {
                if (lock.enteredPassword.length > 0) {
                    respond(lock.enteredPassword)
                }
            }
        }
        onCompleted: result => {
            if (result === PamResult.Success) {
                lock.enteredPassword = ""
                lock.locked = false
            } else {
                lock.authError = "Authentication failed — try again"
                errSound.running = true
                lock.enteredPassword = ""
            }
        }
    }

    Process {
        id: errSound
        command: ["pw-play", "/usr/share/sounds/valkyrieos/stereo/dialog-error.wav"]
    }

    property string enteredPassword: ""
    property string authError: ""

    WlSessionLockSurface {
        Rectangle {
            anchors.fill: parent
            color: Theme.obsidianSolid

            Image {
                anchors.fill: parent
                source: "/usr/share/backgrounds/valkyrieos/fjord-aurora.jpg"
                fillMode: Image.PreserveAspectCrop
            }

            Rectangle {
                anchors.fill: parent
                color: "#770D0F14"
            }

            ColumnLayout {
                anchors.centerIn: parent
                spacing: 18

                Text {
                    id: lockClock
                    Layout.alignment: Qt.AlignHCenter
                    color: Theme.glacier
                    font.family: Theme.fontSans
                    font.pixelSize: 64
                    font.weight: Font.Light
                    text: Qt.formatTime(new Date(), "hh:mm AP")
                    Timer {
                        interval: 10000
                        running: lock.locked
                        repeat: true
                        onTriggered: lockClock.text = Qt.formatTime(new Date(), "hh:mm AP")
                    }
                }

                Rectangle {
                    width: 340
                    height: 170
                    radius: 16
                    color: Theme.obsidian
                    border.width: 1
                    border.color: Theme.frostBorder

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 20
                        spacing: 10

                        Text {
                            Layout.alignment: Qt.AlignHCenter
                            text: "ᚹ  Locked — ValkyrieOS"
                            color: Theme.ice
                            font.family: Theme.fontSans
                            font.pixelSize: 13
                            font.bold: true
                        }

                        Text {
                            Layout.alignment: Qt.AlignHCenter
                            text: "Touch fingerprint sensor or enter password"
                            color: Theme.slateText
                            font.family: Theme.fontSans
                            font.pixelSize: 11
                        }

                        TextField {
                            id: passInput
                            Layout.fillWidth: true
                            height: 38
                            echoMode: TextInput.Password
                            placeholderText: "Password"
                            placeholderTextColor: Theme.slateText
                            color: Theme.glacier
                            focus: true
                            background: Rectangle {
                                radius: 8
                                color: Theme.fjord
                                border.width: 1
                                border.color: passInput.activeFocus ? Theme.ice : Theme.frostBorder
                            }
                            Keys.onReturnPressed: {
                                lock.authError = ""
                                lock.enteredPassword = passInput.text
                                passInput.text = ""
                                if (pam.responseRequired) {
                                    pam.respond(lock.enteredPassword)
                                } else {
                                    pam.start()
                                }
                            }
                        }

                        Text {
                            Layout.alignment: Qt.AlignHCenter
                            text: lock.authError
                            color: Theme.crimson
                            font.family: Theme.fontSans
                            font.pixelSize: 11
                            visible: lock.authError.length > 0
                        }
                    }
                }
            }
        }
    }
}
