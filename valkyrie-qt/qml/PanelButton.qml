import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.impl

// A flat button in the panels that open from the taskbar: an icon and a label, lit on hover,
// tinted with the accent colour when `active`. `underline` marks the chosen tab.
Rectangle {
    id: button
    required property var shell
    property string text: ""
    property string iconName: ""
    property int iconSize: 16
    property bool active: false
    property bool underline: false
    property bool bold: false
    signal clicked()

    implicitWidth: row.implicitWidth + 20
    implicitHeight: Math.max(34, iconSize + 14)
    radius: 10
    color: active && !underline ? shell.alpha(shell.accent, 0.28)
        : active || area.containsMouse || activeFocus ? shell.alpha(shell.raised, 0.9) : "transparent"
    activeFocusOnTab: true

    Rectangle {
        visible: button.underline && button.active
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: 6; rightMargin: 6 }
        height: 2
        radius: 1
        color: button.shell.accent
    }
    RowLayout {
        id: row
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        spacing: 10
        IconImage {
            visible: button.iconName !== ""
            name: button.iconName
            Layout.preferredWidth: button.iconSize
            Layout.preferredHeight: button.iconSize
            sourceSize: Qt.size(button.iconSize, button.iconSize)
            color: button.shell.text
        }
        Text {
            visible: button.text !== ""
            text: button.text
            color: button.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(13 * button.shell.textScale)
            font.weight: button.bold ? Font.DemiBold : Font.Normal
            elide: Text.ElideRight
            Layout.fillWidth: true
        }
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: button.clicked()
    }
    Keys.onReturnPressed: clicked()
    Keys.onSpacePressed: clicked()
    Accessible.role: Accessible.Button
    Accessible.name: text
}
