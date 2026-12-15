import QtQuick
import QtQuick.Layouts

// A thin line between groups of taskbar buttons.
Rectangle {
    required property var shell
    Layout.preferredWidth: 1
    Layout.fillHeight: true
    Layout.topMargin: 12
    Layout.bottomMargin: 12
    Layout.leftMargin: 6
    Layout.rightMargin: 6
    color: shell.border
}
