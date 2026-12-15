import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.impl

// A switch in Quick Settings: a picture, a name and a line saying what it is doing. `on` is
// true, false, or null when this computer cannot do it (then it cannot be pressed).
// When `expandable` is true (Wi-Fi, Bluetooth), a chevron button on the right opens a quick list.
Rectangle {
    id: tile
    required property var shell
    property string name: ""
    property var reading: ({})
    property bool expandable: false
    property bool expanded: false
    readonly property bool available: reading.on !== null && reading.on !== undefined
    signal clicked()
    signal expandClicked()

    implicitHeight: 52
    radius: 14
    opacity: available ? 1 : 0.5
    color: reading.on === true ? shell.alpha(shell.accent, 0.24)
        : (area.containsMouse || expandArea.containsMouse) && available ? shell.alpha(shell.raised, 0.9) : shell.panel
    border.width: activeFocus || expanded ? 2 : 1
    border.color: activeFocus || expanded ? shell.accent : reading.on === true ? shell.alpha(shell.accent, 0.6) : shell.border
    activeFocusOnTab: available
    scale: area.pressed ? 0.96 : 1
    Behavior on scale { NumberAnimation { duration: 100 } }
    Behavior on color { ColorAnimation { duration: 150 } }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: tile.expandable ? 4 : 10
        spacing: 8

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            RowLayout {
                anchors.fill: parent
                spacing: 10
                IconImage {
                    name: tile.reading.icon || ""
                    Layout.preferredWidth: 20
                    Layout.preferredHeight: 20
                    sourceSize: Qt.size(20, 20)
                    color: tile.shell.text
                }
                ColumnLayout {
                    spacing: 0
                    Layout.fillWidth: true
                    Text {
                        text: tile.shell.tr(tile.name)
                        color: tile.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * tile.shell.textScale)
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                        Layout.fillWidth: true
                    }
                    Text {
                        text: tile.shell.tr(tile.reading.text || "")
                        color: tile.shell.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * tile.shell.textScale)
                        elide: Text.ElideRight
                        Layout.fillWidth: true
                    }
                }
            }
            MouseArea {
                id: area
                anchors.fill: parent
                hoverEnabled: true
                enabled: tile.available
                cursorShape: Qt.PointingHandCursor
                onClicked: tile.clicked()
            }
        }

        Rectangle {
            visible: tile.expandable && tile.available
            Layout.preferredWidth: 1
            Layout.preferredHeight: 26
            color: tile.shell.alpha(tile.shell.border, 0.9)
        }

        Rectangle {
            visible: tile.expandable && tile.available
            Layout.preferredWidth: 28
            Layout.preferredHeight: 36
            radius: 10
            color: expandArea.containsMouse ? tile.shell.alpha(tile.shell.accent, 0.25) : "transparent"

            IconImage {
                anchors.centerIn: parent
                name: "go-next-symbolic"
                width: 14
                height: 14
                sourceSize: Qt.size(14, 14)
                color: tile.expanded ? tile.shell.accent : tile.shell.text
                rotation: tile.expanded ? 90 : 0
                Behavior on rotation { NumberAnimation { duration: 130 } }
            }
            MouseArea {
                id: expandArea
                anchors.fill: parent
                hoverEnabled: true
                enabled: tile.available
                cursorShape: Qt.PointingHandCursor
                onClicked: tile.expandClicked()
            }
            Accessible.role: Accessible.Button
            Accessible.name: tile.shell.tr(tile.name) + " " + tile.shell.tr("list")
        }
    }
    Keys.onReturnPressed: if (available) clicked()
    Keys.onSpacePressed: if (available) clicked()
    Accessible.role: Accessible.CheckBox
    Accessible.checkable: true
    Accessible.checked: reading.on === true
    Accessible.name: shell.tr(name)
}
