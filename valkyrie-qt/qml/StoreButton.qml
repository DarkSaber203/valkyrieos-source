import QtQuick
import QtQuick.Controls.Basic

// A button in the Store: accent-coloured for the main action, plain for the others, red for
// removing. While busy it cannot be pressed.
Rectangle {
    id: button
    required property var shell
    property string text: ""
    property bool primary: false
    property bool danger: false
    property bool busy: false
    signal clicked()

    implicitWidth: label.implicitWidth + 30
    implicitHeight: 30
    radius: 10
    opacity: busy ? 0.7 : 1
    color: primary ? (area.containsMouse ? Qt.lighter(shell.accent, 1.1) : shell.accent)
        : danger && area.containsMouse ? "#BF616A"
        : shell.alpha(shell.raised, area.containsMouse ? 1 : 0.95)
    border.width: activeFocus ? 2 : primary ? 0 : 1
    border.color: activeFocus ? (primary ? shell.text : shell.accent) : danger ? "#BF616A" : shell.border
    activeFocusOnTab: true
    Keys.onReturnPressed: if (!busy) clicked()
    Keys.onSpacePressed: if (!busy) clicked()
    Accessible.onPressAction: if (!busy) clicked()
    transform: Translate { y: area.containsMouse && !area.pressed && !button.busy ? -2 : 0 }
    scale: area.pressed ? 0.94 : 1
    Behavior on scale { NumberAnimation { duration: 100 } }

    Text {
        id: label
        anchors.centerIn: parent
        text: button.text
        color: button.primary ? button.shell.accentInk
            : button.danger ? (area.containsMouse ? "#ECEFF4" : "#E0868E") : button.shell.text
        font.family: "Inter"
        font.pixelSize: Math.round(12 * button.shell.textScale)
        font.weight: Font.DemiBold
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        enabled: !button.busy
        cursorShape: Qt.PointingHandCursor
        onClicked: button.clicked()
    }
    Accessible.role: Accessible.Button
    Accessible.name: text
}
