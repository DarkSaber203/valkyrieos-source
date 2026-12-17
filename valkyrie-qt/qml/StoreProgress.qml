import QtQuick

// Real percentage when the package tool emits one; otherwise an honest busy bar.
Item {
    id: root
    required property var shell
    property bool active: false
    property var percent: null
    implicitHeight: active ? 5 : 0
    clip: true

    Rectangle {
        anchors.fill: parent
        radius: 3
        color: root.shell.alpha(root.shell.text, 0.12)
        visible: root.active
        Rectangle {
            id: fill
            height: parent.height
            radius: 3
            color: root.shell.accent
            width: root.percent !== null ? parent.width * Math.max(0, Math.min(100, root.percent)) / 100 : parent.width * 0.32
            x: root.percent !== null ? 0 : -width
            NumberAnimation on x {
                running: root.active && root.percent === null
                from: -fill.width
                to: fill.parent ? fill.parent.width : 0
                duration: 1000
                loops: Animation.Infinite
            }
            Behavior on width { NumberAnimation { duration: 180 } }
        }
    }
}
