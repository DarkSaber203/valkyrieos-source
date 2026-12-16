import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// A taskbar button: an icon (from the icon theme or a file), a hover highlight and a tooltip.
// Left, middle and right clicks are reported; anything placed inside it is drawn over the icon.
Item {
    id: root
    required property var shell
    property string iconName: ""
    property string iconSource: ""
    // Symbolic icons take the text colour; app icons keep their own.
    property bool symbolic: true
    // Tighter hit boxes for neighboring status/tray icons; regular launcher and app buttons keep
    // the roomier taskbar spacing.
    property bool compact: false
    property int iconSize: 18
    property string tip: ""
    property bool active: false
    property alias hovered: mouse.containsMouse
    property alias iconItem: icon
    signal clicked()
    signal middleClicked()
    signal rightClicked(real x, real y)

    implicitWidth: root.compact ? 32 : Math.max(38, iconSize + 12)
    implicitHeight: Math.max(38, iconSize + 10)

    Rectangle {
        anchors.fill: parent
        radius: 12
        color: mouse.containsMouse || root.active ? root.shell.alpha(root.shell.accent, mouse.pressed ? 0.26 : 0.16) : "transparent"
        border.width: root.shell.contrast && mouse.containsMouse ? 2 : 0
        border.color: root.shell.text
    }
    IconImage {
        id: icon
        anchors.centerIn: parent
        name: root.iconSource === "" ? root.iconName : ""
        source: root.iconSource
        sourceSize: Qt.size(root.iconSize, root.iconSize)
        width: root.iconSize
        height: root.iconSize
        color: root.symbolic ? root.shell.text : "transparent"
    }
    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
        onClicked: (event) => {
            if (event.button === Qt.RightButton)
                root.rightClicked(event.x, event.y)
            else if (event.button === Qt.MiddleButton)
                root.middleClicked()
            else
                root.clicked()
        }
    }
    ToolTip {
        popupType: Popup.Window
        visible: mouse.containsMouse && root.tip !== "" && !mouse.pressed
        delay: 600
        text: root.tip
        contentItem: Text {
            text: root.tip
            color: root.shell.text
            font.pixelSize: Math.round(12 * root.shell.textScale)
            font.family: "Inter"
        }
        background: Rectangle {
            color: root.shell.panel
            radius: 8
            border.color: root.shell.alpha(root.shell.accent, 0.35)
        }
    }
}
