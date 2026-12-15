import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// A level from `from` to 100 with a button for its picture (mute, for the volume). While dragging,
// changes are throttled (~35 ms) so updates feel live and smooth; while pressed or settling,
// external polls do not yank the handle back.
RowLayout {
    id: root
    required property var shell
    property string name: ""
    property string iconName: ""
    property int level: 0
    property int from: 0
    property int to: 100
    readonly property alias pressed: slider.pressed
    readonly property bool settling: slider.pressed || throttle.running || settle.running
    signal moved(int level)
    signal iconClicked()

    spacing: 10

    Rectangle {
        Layout.preferredWidth: 30; Layout.preferredHeight: 30
        radius: 15
        color: button.containsMouse ? root.shell.alpha(root.shell.raised, 0.9) : "transparent"
        scale: button.pressed ? 0.94 : 1
        IconImage {
            anchors.centerIn: parent
            name: root.iconName
            width: 18; height: 18
            sourceSize: Qt.size(18, 18)
            color: root.shell.text
        }
        MouseArea {
            id: button
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: root.iconClicked()
        }
        Accessible.role: Accessible.Button
        Accessible.name: root.shell.tr(root.name)
    }
    Slider {
        id: slider
        Layout.fillWidth: true
        from: root.from
        to: root.to
        stepSize: 1
        live: true
        Accessible.name: root.shell.tr(root.name)
        property bool pending: false
        property int lastSent: -1

        Component.onCompleted: slider.value = root.level
        Connections {
            target: root
            function onLevelChanged() {
                if (!root.settling)
                    slider.value = root.level
            }
        }

        function emitValue() {
            const v = Math.round(slider.value)
            if (v !== slider.lastSent) {
                slider.lastSent = v
                root.moved(v)
            }
            slider.pending = false
        }

        onMoved: {
            settle.restart()
            if (!throttle.running) {
                slider.emitValue()
                throttle.start()
            } else {
                slider.pending = true
            }
        }
        onPressedChanged: {
            if (!slider.pressed) {
                throttle.stop()
                if (slider.pending || Math.round(slider.value) !== slider.lastSent)
                    slider.emitValue()
                settle.restart()
            } else {
                slider.lastSent = -1
            }
        }
        Timer {
            id: throttle
            interval: 35
            onTriggered: {
                if (slider.pending) {
                    slider.emitValue()
                    if (slider.pressed)
                        throttle.start()
                }
            }
        }
        Timer {
            id: settle
            interval: 600
            onTriggered: if (!slider.pressed && !throttle.running) slider.value = root.level
        }
        background: Rectangle {
            x: slider.leftPadding
            y: slider.topPadding + slider.availableHeight / 2 - height / 2
            width: slider.availableWidth
            height: 5
            radius: 3
            color: root.shell.border
            Rectangle {
                width: slider.visualPosition * parent.width
                height: parent.height
                radius: 3
                color: root.shell.accent
            }
        }
        handle: Rectangle {
            x: slider.leftPadding + slider.visualPosition * (slider.availableWidth - width)
            y: slider.topPadding + slider.availableHeight / 2 - height / 2
            width: 16; height: 16
            radius: 8
            color: "#ECEFF4"
            border.width: slider.activeFocus ? 2 : 0
            border.color: root.shell.accent
            scale: slider.pressed ? 1.15 : 1
            Behavior on scale { NumberAnimation { duration: 100 } }
        }
    }
}
