import QtQuick 2.15
import QtQuick.Controls 2.15

// The login screen: the wallpaper blurred, with the sign-in card as frosted glass, like the lock
// screen and the windows on the desktop.
Rectangle {
    id: root
    width: 1920
    height: 1080
    color: "#0D0F14"

    property int sessionIndex: sessionModel.lastIndex >= 0 ? sessionModel.lastIndex : 0
    property bool failed: false
    property bool busy: false
    property string infoText: ""
    readonly property bool capsOn: typeof keyboard !== "undefined" && keyboard && keyboard.capsLock

    function submitLogin() {
        if (root.busy)
            return
        root.failed = false
        root.infoText = ""
        root.busy = true
        sddm.login(userField.text, passField.text, root.sessionIndex)
    }

    Image {
        anchors.fill: parent
        source: config.background
        fillMode: Image.PreserveAspectCrop
    }

    // Blurred on top where this Qt can do it.
    Loader {
        anchors.fill: parent
        source: "Blur.qml"
        onLoaded: item.picture = config.background
    }

    Rectangle {
        anchors.fill: parent
        color: "#660D0F14"
    }

    Column {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        anchors.topMargin: 96
        spacing: 4

        Text {
            id: clock
            anchors.horizontalCenter: parent.horizontalCenter
            color: "#ECEFF4"
            font.pixelSize: 64
            font.weight: Font.Light
            text: Qt.formatTime(new Date(), "h:mm AP")
            Timer {
                interval: 10000
                running: true
                repeat: true
                onTriggered: clock.text = Qt.formatTime(new Date(), "h:mm AP")
            }
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            color: "#D8DEE9"
            font.pixelSize: 16
            text: Qt.formatDate(new Date(), "dddd, MMMM d")
        }
    }

    // Soft shadow under the card.
    Rectangle {
        width: card.width + 24
        height: card.height + 24
        anchors.centerIn: card
        anchors.verticalCenterOffset: 8
        radius: 30
        color: "#33000000"
    }

    Rectangle {
        id: card
        width: 380
        height: 360
        anchors.centerIn: parent
        anchors.verticalCenterOffset: 50
        radius: 22
        color: "#C0161A22"
        border.width: 1
        border.color: root.failed ? "#BF616A" : "#40FFFFFF"

        transform: Translate { id: shake }
        SequentialAnimation {
            id: shaking
            NumberAnimation { target: shake; property: "x"; to: -16; duration: 60 }
            NumberAnimation { target: shake; property: "x"; to: 16; duration: 90 }
            NumberAnimation { target: shake; property: "x"; to: -10; duration: 80 }
            NumberAnimation { target: shake; property: "x"; to: 0; duration: 60 }
        }

        Column {
            anchors.fill: parent
            anchors.margins: 28
            spacing: 14

            // User profile picture from /var/lib/AccountsService/icons/USER, or initial fallback.
            Rectangle {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 64
                height: 64
                radius: 32
                color: "#3388C0D0"
                border.width: 1
                border.color: "#6688C0D0"

                Loader {
                    id: avatarLoader
                    anchors.fill: parent
                    anchors.margins: 1
                    source: "AvatarPhoto.qml"
                    readonly property url iconUrl: userField.text.length > 0 && !userField.text.includes("/")
                        ? ("file:///var/lib/AccountsService/icons/" + userField.text) : ""
                    onLoaded: item.picture = Qt.binding(function() { return avatarLoader.iconUrl })
                }

                Text {
                    anchors.centerIn: parent
                    visible: !(avatarLoader.item && avatarLoader.item.ready)
                    text: userField.text.length > 0 ? userField.text.charAt(0).toUpperCase() : "?"
                    color: "#ECEFF4"
                    font.pixelSize: 28
                    font.weight: Font.Medium
                }
            }

            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: "ValkyrieOS"
                color: "#ECEFF4"
                font.pixelSize: 16
                font.bold: true
            }

            TextField {
                id: userField
                width: parent.width
                height: 40
                text: userModel.lastUser
                placeholderText: "Username"
                color: "#ECEFF4"
                placeholderTextColor: "#A3B1C2"
                leftPadding: 14
                background: Rectangle {
                    radius: 10
                    color: "#66222834"
                    border.width: 1
                    border.color: userField.activeFocus ? "#88C0D0" : "#33FFFFFF"
                }
            }

            TextField {
                id: passField
                width: parent.width
                height: 40
                echoMode: TextInput.Password
                placeholderText: "Password"
                color: "#ECEFF4"
                placeholderTextColor: "#A3B1C2"
                leftPadding: 14
                focus: true
                enabled: !root.busy
                Keys.onReturnPressed: root.submitLogin()
                Keys.onEnterPressed: root.submitLogin()
                onTextChanged: { root.failed = false; root.infoText = "" }
                background: Rectangle {
                    radius: 10
                    color: "#66222834"
                    border.width: root.failed ? 2 : 1
                    border.color: root.failed ? "#BF616A" : (passField.activeFocus ? "#88C0D0" : "#33FFFFFF")
                }
            }

            // One line for status or what is wrong, so the card does not jump.
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                height: 16
                text: root.failed ? "That password did not work"
                    : root.infoText !== "" ? root.infoText
                    : root.busy ? "Signing in…"
                    : (root.capsOn ? "Caps Lock is on" : "")
                color: root.failed ? "#E5A0A6" : "#A3B1C2"
                font.pixelSize: 12
            }

            Button {
                width: parent.width
                height: 40
                enabled: !root.busy
                text: root.busy ? "Signing in…" : "Sign In"
                onClicked: root.submitLogin()
                contentItem: Text {
                    text: parent.text
                    color: "#0D0F14"
                    font.bold: true
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
                background: Rectangle {
                    radius: 10
                    color: parent.hovered ? "#8FBCBB" : "#88C0D0"
                }
            }
        }
    }

    // Restart and shut down, bottom right.
    Row {
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 28
        spacing: 12
        visible: sddm.canReboot || sddm.canPowerOff

        Button {
            visible: sddm.canReboot
            text: "Restart"
            onClicked: sddm.reboot()
            contentItem: Text { text: parent.text; color: "#ECEFF4"; font.pixelSize: 13; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter }
            background: Rectangle { radius: 10; color: parent.hovered ? "#99222834" : "#66161A22"; border.width: 1; border.color: "#33FFFFFF" }
        }
        Button {
            visible: sddm.canPowerOff
            text: "Shut down"
            onClicked: sddm.powerOff()
            contentItem: Text { text: parent.text; color: "#ECEFF4"; font.pixelSize: 13; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter }
            background: Rectangle { radius: 10; color: parent.hovered ? "#99222834" : "#66161A22"; border.width: 1; border.color: "#33FFFFFF" }
        }
    }

    Connections {
        target: sddm
        function onLoginFailed() {
            root.busy = false
            root.infoText = ""
            passField.text = ""
            root.failed = true
            shaking.start()
            passField.forceActiveFocus()
        }
        function onLoginSucceeded() {
            root.infoText = ""
        }
        function onInformationMessage(message) {
            if (message && message.length > 0)
                root.infoText = message
        }
        function onErrorMessage(message) {
            if (message && message.length > 0)
                root.infoText = message
        }
    }
}
