import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.impl

// Settings > About: the logo, then what software and hardware this computer runs.
Column {
    id: root
    required property var shell
    required property var info
    signal sent(var value)

    spacing: 14

    component Table: Column {
        id: table
        property string title: ""
        property var facts: []
        property bool serial: false
        width: root.width
        spacing: 7
        Text {
            width: parent.width
            topPadding: 10
            bottomPadding: 4
            horizontalAlignment: Text.AlignHCenter
            text: table.title
            color: root.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(16 * root.shell.textScale)
            font.weight: Font.Bold
            Accessible.role: Accessible.Heading
            Accessible.name: text
        }
        Repeater {
            model: table.facts
            delegate: Row {
                id: fact
                required property var modelData
                spacing: 10
                Text {
                    width: (root.width - 10) / 2
                    horizontalAlignment: Text.AlignRight
                    text: fact.modelData.label + ":"
                    color: root.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * root.shell.textScale)
                    wrapMode: Text.WordWrap
                }
                TextEdit {
                    width: (root.width - 10) / 2
                    text: fact.modelData.value
                    readOnly: true
                    selectByMouse: true
                    selectionColor: root.shell.alpha(root.shell.accent, 0.45)
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * root.shell.textScale)
                    wrapMode: TextEdit.WordWrap
                }
            }
        }
        // Only readable as administrator, so it is asked for when wanted.
        Row {
            visible: table.serial && root.info.serial !== null
            spacing: 10
            Text {
                width: (root.width - 10) / 2
                anchors.verticalCenter: parent.verticalCenter
                horizontalAlignment: Text.AlignRight
                text: root.shell.tr("Serial Number") + ":"
                color: root.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
            }
            StoreButton {
                visible: root.info.serial !== null && root.info.serial.number === undefined
                shell: root.shell
                busy: root.info.serial !== null && !!root.info.serial.asking
                text: root.shell.tr("Show")
                onClicked: root.sent("serial")
            }
            TextEdit {
                visible: root.info.serial !== null && root.info.serial.number !== undefined
                text: root.info.serial !== null && root.info.serial.number !== undefined ? root.info.serial.number : ""
                readOnly: true
                selectByMouse: true
                color: root.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
            }
        }
    }

    RowLayout {
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: 20
        IconImage {
            name: "valkyrieos-logo"
            Layout.preferredWidth: 112
            Layout.preferredHeight: 112
            sourceSize: Qt.size(112, 112)
        }
        Column {
            Layout.alignment: Qt.AlignVCenter
            spacing: 4
            Text {
                text: root.info.name
                color: root.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(24 * root.shell.textScale)
                font.weight: Font.Bold
            }
            Text {
                visible: !!root.info.link
                text: root.info.link || ""
                color: root.shell.accent
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
                font.underline: linkArea.containsMouse
                MouseArea {
                    id: linkArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Qt.openUrlExternally(root.info.link)
                }
                Accessible.role: Accessible.Link
                Accessible.name: text
            }
        }
    }

    RowLayout {
        width: root.width
        spacing: 8
        Text {
            text: root.shell.tr("Computer name")
            color: root.shell.dim
            font.family: "Inter"
            font.pixelSize: Math.round(13 * root.shell.textScale)
        }
        SettingsField {
            id: hostnameField
            Layout.fillWidth: true
            shell: root.shell
            placeholderText: root.shell.tr("Computer name")
            text: root.info.hostname || ""
            validator: RegularExpressionValidator {
                regularExpression: /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$/
            }
            onAccepted: if (acceptableInput && text.trim() !== root.info.hostname) root.sent({ hostname: text.trim() })
        }
        StoreButton {
            shell: root.shell
            text: root.shell.tr("Change")
            busy: !hostnameField.acceptableInput || hostnameField.text.trim() === root.info.hostname
            onClicked: root.sent({ hostname: hostnameField.text.trim() })
        }
    }
    Text {
        width: root.width
        text: root.shell.tr("This name is visible to other devices on your local network.")
        color: root.shell.dim
        font.family: "Inter"
        font.pixelSize: Math.round(11 * root.shell.textScale)
        wrapMode: Text.WordWrap
    }

    Table { title: root.shell.tr("Software"); facts: root.info.software }
    Table { title: root.shell.tr("Hardware"); facts: root.info.hardware; serial: true }

    // The serial number stays out of what is copied, since this gets pasted into bug reports.
    TextEdit { id: clipboard; visible: false }
    StoreButton {
        id: copyButton
        anchors.horizontalCenter: parent.horizontalCenter
        shell: root.shell
        text: root.shell.tr("Copy these details")
        onClicked: {
            clipboard.text = root.info.copy
            clipboard.selectAll()
            clipboard.copy()
            text = root.shell.tr("Copied")
        }
    }
}
