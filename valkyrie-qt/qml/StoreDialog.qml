import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic

// A question over the window: a title, an explanation, Cancel and one button to go ahead
// (red when it is risky).
Popup {
    id: dialog
    required property var shell
    property string title: ""
    property string text: ""
    property string accept: ""
    property bool danger: false
    signal accepted()

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(520, parent ? parent.width - 80 : 520)
    modal: true
    focus: true
    padding: 24
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

    Overlay.modal: Rectangle { color: "#66000000" }
    background: Rectangle {
        radius: 18
        color: dialog.shell.panel
        border.width: dialog.shell.contrast ? 2 : 1
        border.color: dialog.danger ? "#EBCB8B" : dialog.shell.alpha(dialog.shell.accent, 0.35)
    }

    contentItem: ColumnLayout {
        spacing: 16
        Text {
            Layout.fillWidth: true
            text: dialog.title
            color: dialog.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(18 * dialog.shell.textScale)
            font.weight: Font.Bold
            wrapMode: Text.WordWrap
        }
        Text {
            Layout.fillWidth: true
            text: dialog.text
            color: dialog.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(13 * dialog.shell.textScale)
            wrapMode: Text.WordWrap
            lineHeight: 1.2
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            spacing: 10
            StoreButton {
                shell: dialog.shell
                text: dialog.shell.tr("Cancel")
                onClicked: dialog.close()
            }
            StoreButton {
                shell: dialog.shell
                primary: !dialog.danger
                danger: dialog.danger
                text: dialog.accept
                onClicked: { dialog.close(); dialog.accepted() }
            }
        }
    }
}
