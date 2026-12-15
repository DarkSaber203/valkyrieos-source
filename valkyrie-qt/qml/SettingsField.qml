import QtQuick
import QtQuick.Controls.Basic

// A text field in Settings.
TextField {
    id: field
    required property var shell

    implicitHeight: 34
    placeholderTextColor: shell.dim
    color: shell.text
    font.family: "Inter"
    font.pixelSize: Math.round(13 * shell.textScale)
    leftPadding: 12
    rightPadding: 12
    selectByMouse: true
    selectionColor: shell.alpha(shell.accent, 0.45)
    opacity: enabled ? 1 : 0.6
    background: Rectangle {
        radius: 10
        color: field.shell.alpha(field.shell.raised, 0.75)
        border.width: field.activeFocus ? 2 : 1
        border.color: field.activeFocus ? field.shell.accent : field.shell.alpha(field.shell.border, 0.9)
    }
    Accessible.name: placeholderText
}
