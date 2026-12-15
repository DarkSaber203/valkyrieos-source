import QtQuick
import QtQuick.Layouts

// One app in the launcher's list: its icon, name and description.
Rectangle {
    id: row
    required property var shell
    required property string name
    required property string comment
    required property string icon
    property bool current: false
    signal open()
    signal menu(real x, real y)

    height: 52
    radius: 10
    color: current || area.containsMouse ? shell.alpha(shell.accent, 0.22) : "transparent"

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        spacing: 12
        StoreIcon { icon: row.icon; size: 36 }
        ColumnLayout {
            spacing: 1
            Layout.fillWidth: true
            Text {
                text: row.name
                color: row.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * row.shell.textScale)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
            Text {
                visible: row.comment !== ""
                text: row.comment
                color: row.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * row.shell.textScale)
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
        }
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: Qt.PointingHandCursor
        onClicked: (event) => event.button === Qt.RightButton ? row.menu(event.x, event.y) : row.open()
    }
    Accessible.role: Accessible.Button
    Accessible.name: name
}
