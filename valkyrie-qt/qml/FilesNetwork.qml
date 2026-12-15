import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// Files' Network view: connect to a server by its address, the places connected now, the saved
// servers and what was found nearby. `info` is FilesModel.network.
Flickable {
    id: root
    required property var shell
    required property var files
    property var info: ({})
    signal serverMenu(string address, var item, real x, real y)

    contentHeight: column.implicitHeight + 40
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

    function focusAddress() { address.forceActiveFocus() }

    component Heading: Text {
        Layout.fillWidth: true
        Layout.topMargin: 14
        color: root.shell.text
        font.family: "Inter"
        font.pixelSize: Math.round(15 * root.shell.textScale)
        font.weight: Font.Bold
    }

    component Place: Rectangle {
        id: place
        property string icon: ""
        property string title: ""
        property string detail: ""
        property string address: ""
        signal activated()
        Layout.fillWidth: true
        implicitHeight: 54
        radius: 12
        color: area.containsMouse ? root.shell.alpha(root.shell.raised, 0.9) : root.shell.alpha(root.shell.raised, 0.5)
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            spacing: 12
            IconImage {
                name: place.icon
                Layout.preferredWidth: 32
                Layout.preferredHeight: 32
                sourceSize: Qt.size(32, 32)
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 1
                Text {
                    Layout.fillWidth: true
                    text: place.title
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * root.shell.textScale)
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                Text {
                    Layout.fillWidth: true
                    text: place.detail
                    color: root.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * root.shell.textScale)
                    elide: Text.ElideMiddle
                }
            }
        }
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton && place.address !== "")
                    root.serverMenu(place.address, place, mouse.x, mouse.y)
                else if (mouse.button === Qt.LeftButton)
                    place.activated()
            }
        }
        Accessible.role: Accessible.Button
        Accessible.name: title
    }

    component Note: Text {
        Layout.fillWidth: true
        color: root.shell.dim
        font.family: "Inter"
        font.pixelSize: Math.round(12 * root.shell.textScale)
        wrapMode: Text.WordWrap
    }

    ColumnLayout {
        id: column
        x: 24
        y: 10
        width: Math.min(720, root.width - 48)
        spacing: 8

        Heading { text: root.shell.tr("Connect to a server") }
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            SettingsField {
                id: address
                Layout.fillWidth: true
                shell: root.shell
                placeholderText: "smb://computer/share, sftp://name@computer, nfs://…"
                onAccepted: if (text.trim() !== "") root.files.connect(text)
            }
            StoreButton {
                shell: root.shell
                primary: true
                text: root.shell.tr("Connect")
                onClicked: if (address.text.trim() !== "") root.files.connect(address.text)
            }
        }

        Heading {
            text: root.shell.tr("Connected")
            visible: (root.info.connected || []).length > 0
        }
        Repeater {
            model: root.info.connected || []
            delegate: Place {
                required property var modelData
                icon: "folder-remote"
                title: modelData.name
                detail: modelData.address
                address: modelData.address
                onActivated: root.files.go(modelData.path)
            }
        }

        Heading {
            text: root.shell.tr("Saved servers")
            visible: (root.info.saved || []).length > 0
        }
        Repeater {
            model: root.info.saved || []
            delegate: Place {
                required property var modelData
                icon: "network-server"
                title: modelData.name
                detail: modelData.address
                address: modelData.address
                onActivated: root.files.connect(modelData.address)
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Heading { text: root.shell.tr("On this network") }
            StoreButton {
                Layout.topMargin: 14
                shell: root.shell
                text: root.shell.tr("Look again")
                busy: !!root.info.looking
                onClicked: root.files.lookNearby()
            }
        }
        Note {
            visible: !!root.info.looking
            text: root.shell.tr("Looking…")
        }
        Note {
            readonly property var nearby: root.info.nearby
            visible: !root.info.looking && (typeof nearby === "string" || (Array.isArray(nearby) && nearby.length === 0))
            text: typeof nearby === "string" ? root.shell.tr("Cannot look") + ": " + nearby
                : root.shell.tr("Nothing found. You can still connect by typing an address above.")
        }
        Repeater {
            model: !root.info.looking && Array.isArray(root.info.nearby) ? root.info.nearby : []
            delegate: Place {
                required property var modelData
                icon: "network-workgroup"
                title: modelData.name
                detail: modelData.kind + " · " + modelData.address
                onActivated: root.files.connect(modelData.address)
            }
        }
    }
}
