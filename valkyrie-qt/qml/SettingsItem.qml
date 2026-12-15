import QtQuick
import QtQuick.Layouts

// One thing on a Settings page: a heading, a note, a row with its controls, a line of buttons,
// a level bar, or something only one page has (SettingsSpecial).
Item {
    id: root
    required property var shell
    required property var backend
    required property var item

    implicitHeight: shown.implicitHeight

    Loader {
        id: shown
        width: root.width
        sourceComponent: root.item.kind === "section" ? sectionView
            : root.item.kind === "note" ? noteView
            : root.item.kind === "row" ? rowView
            : root.item.kind === "line" ? lineView
            : root.item.kind === "level" ? levelView
            : specialView
    }

    Component {
        id: sectionView
        Text {
            topPadding: 18
            bottomPadding: 2
            text: root.item.text
            color: root.shell.accent
            font.family: "Inter"
            font.pixelSize: Math.round(14 * root.shell.textScale)
            font.weight: Font.Bold
            Accessible.role: Accessible.Heading
            Accessible.name: text
        }
    }

    Component {
        id: noteView
        Text {
            leftPadding: 4
            rightPadding: 4
            text: root.item.text
            color: root.shell.dim
            font.family: "Inter"
            font.pixelSize: Math.round(12 * root.shell.textScale)
            wrapMode: Text.WordWrap
            lineHeight: 1.15
        }
    }

    Component {
        id: rowView
        Rectangle {
            implicitHeight: Math.max(50, rowLayout.implicitHeight + 16)
            radius: 12
            color: root.shell.alpha(root.shell.raised, 0.55)
            border.width: root.shell.contrast ? 1 : 0
            border.color: root.shell.border
            RowLayout {
                id: rowLayout
                anchors.fill: parent
                anchors.leftMargin: 16
                anchors.rightMargin: 12
                spacing: 12
                Text {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 120
                    text: root.item.title
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * root.shell.textScale)
                    wrapMode: Text.WordWrap
                }
                Repeater {
                    model: root.item.controls
                    delegate: SettingsControl {
                        required property var modelData
                        Layout.maximumWidth: Math.max(160, rowLayout.width * 0.6)
                        shell: root.shell
                        backend: root.backend
                        control: modelData
                        title: root.item.title
                    }
                }
            }
        }
    }

    Component {
        id: lineView
        Flow {
            spacing: 8
            topPadding: 4
            bottomPadding: 4
            Repeater {
                model: root.item.buttons
                delegate: SettingsControl {
                    required property var modelData
                    shell: root.shell
                    backend: root.backend
                    control: modelData
                }
            }
        }
    }

    Component {
        id: levelView
        Rectangle {
            implicitHeight: 8
            radius: 4
            color: root.shell.border
            Rectangle {
                width: parent.width * Math.max(0, Math.min(1, root.item.value))
                height: parent.height
                radius: 4
                color: root.item.value > 0.9 ? "#BF616A" : root.shell.accent
            }
            Accessible.role: Accessible.ProgressBar
        }
    }

    Component {
        id: specialView
        SettingsSpecial {
            shell: root.shell
            backend: root.backend
            name: root.item.name
            info: root.item.data
            action: root.item.action
        }
    }
}
