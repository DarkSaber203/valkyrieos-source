import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.impl

// A notification, in a pop-up and in the centre: its picture, who sent it (and when), the
// title, the text and any buttons. `notice` holds sender, icon, title, body, critical, and for
// pop-ups actionsJson ([[key, words]]) and when for the centre.
Rectangle {
    id: card
    required property var shell
    property var notice: ({})
    property bool popup: false
    property bool expanded: false
    readonly property bool hovered: hover.hovered
    readonly property var actions: notice.actionsJson ? JSON.parse(notice.actionsJson) : []
    signal dismissed()
    signal activated()
    signal action(string key)
    signal menu(real x, real y)

    implicitHeight: row.implicitHeight + 24
    radius: 14
    color: popup ? shell.alpha(shell.panel, 0.97) : shell.panel
    border.width: notice.critical ? 2 : 1
    border.color: notice.critical ? "#BF616A" : popup ? shell.alpha(shell.accent, 0.4) : shell.border

    HoverHandler { id: hover }
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: Qt.PointingHandCursor
        onClicked: (event) => event.button === Qt.RightButton ? card.menu(event.x, event.y) : card.activated()
    }

    RowLayout {
        id: row
        anchors.fill: parent
        anchors.margins: 12
        spacing: 12

        // A picture file it names, a themed icon, or the bell.
        Item {
            id: picture
            Layout.preferredWidth: 32
            Layout.preferredHeight: 32
            Layout.alignment: Qt.AlignTop
            readonly property string icon: card.notice.icon || ""
            readonly property bool isFile: icon.startsWith("/") || icon.startsWith("file://")
            Image {
                id: file
                anchors.fill: parent
                visible: picture.isFile && status === Image.Ready
                source: !picture.isFile ? "" : picture.icon.startsWith("/") ? "file://" + picture.icon : picture.icon
                sourceSize: Qt.size(64, 64)
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                smooth: true
            }
            IconImage {
                id: themed
                anchors.fill: parent
                visible: !picture.isFile && status === Image.Ready
                name: !picture.isFile ? picture.icon : ""
                sourceSize: Qt.size(32, 32)
            }
            IconImage {
                anchors.fill: parent
                visible: !file.visible && !themed.visible
                name: "valkyrie-bell-symbolic"
                sourceSize: Qt.size(32, 32)
                color: card.shell.text
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignTop
            spacing: 3
            Text {
                text: card.shell.tr(card.notice.sender || "") + (card.notice.when ? " · " + card.shell.tr(card.notice.when) : "")
                textFormat: Text.PlainText
                color: card.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(11 * card.shell.textScale)
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
            Text {
                visible: text !== ""
                text: card.notice.title || ""
                textFormat: Text.PlainText
                color: card.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * card.shell.textScale)
                font.weight: Font.Bold
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                maximumLineCount: card.expanded ? 14 : 2
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
            Text {
                visible: text !== ""
                text: card.notice.body || ""
                textFormat: Text.PlainText
                color: card.shell.alpha(card.shell.text, 0.86)
                font.family: "Inter"
                font.pixelSize: Math.round(12 * card.shell.textScale)
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                maximumLineCount: card.expanded ? 128 : 4
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
            Flow {
                visible: card.actions.length > 0
                Layout.fillWidth: true
                Layout.topMargin: 4
                spacing: 6
                Repeater {
                    model: card.actions
                    delegate: StoreButton {
                        required property var modelData
                        shell: card.shell
                        text: modelData[1]
                        onClicked: card.action(modelData[0])
                    }
                }
            }
        }

        Rectangle {
            Layout.alignment: Qt.AlignTop
            Layout.preferredWidth: 24; Layout.preferredHeight: 24
            radius: 12
            color: closeArea.containsMouse ? card.shell.alpha(card.shell.accent, 0.2) : "transparent"
            IconImage {
                anchors.centerIn: parent
                name: "window-close-symbolic"
                width: 14; height: 14
                sourceSize: Qt.size(14, 14)
                color: card.shell.text
            }
            MouseArea {
                id: closeArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: card.dismissed()
            }
            Accessible.role: Accessible.Button
            Accessible.name: card.shell.tr(card.popup ? "Dismiss" : "Remove")
        }
    }
    Accessible.role: Accessible.Notification
    Accessible.name: (notice.title || "") + ". " + (notice.body || "")
}
