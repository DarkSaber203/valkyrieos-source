import QtQuick
import QtQuick.Effects

// Circular user avatar: displays a cropped profile photo when available, otherwise falls back
// to initials in a tinted accent circle.
Item {
    id: root
    required property var shell
    property string avatarUrl: ""
    property string letters: ""
    property int size: 40
    property int ringWidth: 1
    property bool highlight: false

    implicitWidth: size
    implicitHeight: size
    readonly property bool hasPhoto: photo.status === Image.Ready

    Rectangle {
        anchors.fill: parent
        radius: root.size / 2
        color: root.shell.alpha(root.shell.accent, 0.28)
        visible: !root.hasPhoto
        Text {
            anchors.centerIn: parent
            text: root.letters
            color: root.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(root.size * 0.38)
            font.weight: Font.Bold
        }
    }

    Image {
        id: photo
        anchors.fill: parent
        source: root.avatarUrl ? Qt.url(root.avatarUrl) : ""
        fillMode: Image.PreserveAspectCrop
        smooth: true
        mipmap: true
        cache: false
        visible: false
    }

    Item {
        id: circleMask
        anchors.fill: parent
        layer.enabled: true
        visible: false
        Rectangle {
            anchors.fill: parent
            radius: root.size / 2
            color: "#FFFFFF"
        }
    }

    MultiEffect {
        anchors.fill: parent
        source: photo
        visible: root.hasPhoto
        maskEnabled: true
        maskSource: circleMask
    }

    Rectangle {
        anchors.fill: parent
        radius: root.size / 2
        color: "transparent"
        border.width: root.highlight ? 2 : root.ringWidth
        border.color: root.highlight ? root.shell.accent : root.shell.alpha(root.shell.accent, 0.75)
    }
}
