import QtQuick
import QtQuick.Layouts

// Settings > Shortcuts: what each shortcut does and its keys. Clicking the keys listens for new
// ones (Odin lets them through to this window while it does); Esc stops listening.
Column {
    id: root
    required property var shell
    required property var info
    signal sent(var value)

    // The shortcut listening for keys ("" for none).
    property string listening: ""
    // Keys were sent for this one: its old keys are not shown while Odin takes the new ones.
    property string sentFor: ""

    spacing: 6

    function listen(id) {
        listening = id
        sent({ capture: true })
        catcher.forceActiveFocus()
    }
    function stop() {
        if (listening !== "") {
            listening = ""
            sent({ capture: false })
        }
    }
    // Shift, Control, Meta, Alt, Caps Lock, Num Lock, Scroll Lock, Super, Hyper, AltGr.
    function modifierOnly(key) {
        return (key >= 0x01000020 && key <= 0x01000026) || (key >= 0x01000053 && key <= 0x01000057) || key === 0x01001103
    }


    Item {
        id: catcher
        width: 1; height: 1
        Keys.onPressed: (event) => {
            event.accepted = true
            if (root.listening === "")
                return
            if (event.key === Qt.Key_Escape && event.modifiers === Qt.NoModifier) {
                root.stop()
                return
            }
            if (root.modifierOnly(event.key))
                return
            const id = root.listening
            root.listening = ""
            root.sentFor = id
            root.sent({ id: id, key: event.key, modifiers: event.modifiers })
        }
        onActiveFocusChanged: if (!activeFocus) root.stop()
    }

    Text {
        width: root.width
        visible: root.info.status !== ""
        text: root.info.status
        color: "#E0868E"
        font.family: "Inter"
        font.pixelSize: Math.round(13 * root.shell.textScale)
        font.weight: Font.DemiBold
        wrapMode: Text.WordWrap
    }

    Repeater {
        model: root.info.list
        delegate: Rectangle {
            id: line
            required property var modelData
            readonly property bool waiting: root.listening === modelData.id
            width: root.width
            height: 48
            radius: 12
            color: root.shell.alpha(root.shell.raised, 0.55)
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 16
                anchors.rightMargin: 10
                spacing: 10
                Text {
                    Layout.fillWidth: true
                    text: line.modelData.label
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * root.shell.textScale)
                    elide: Text.ElideRight
                }
                StoreButton {
                    visible: line.modelData.changed && !line.waiting
                    shell: root.shell
                    text: root.info.reset
                    onClicked: { root.sentFor = line.modelData.id; root.sent({ reset: line.modelData.id }) }
                }
                Rectangle {
                    id: keys
                    Layout.preferredWidth: Math.max(150, keysText.implicitWidth + 28)
                    Layout.preferredHeight: 32
                    radius: 8
                    color: line.waiting ? root.shell.alpha(root.shell.accent, 0.25) : keysArea.containsMouse ? root.shell.alpha(root.shell.raised, 1) : root.shell.alpha(root.shell.bg, 0.6)
                    border.width: line.waiting ? 2 : 1
                    border.color: line.waiting ? root.shell.accent : root.shell.border
                    Text {
                        id: keysText
                        anchors.centerIn: parent
                        text: line.waiting ? root.info.waiting : root.sentFor === line.modelData.id ? "…" : line.modelData.keys
                        color: root.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * root.shell.textScale)
                        font.weight: Font.DemiBold
                    }
                    MouseArea {
                        id: keysArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: line.waiting ? root.stop() : root.listen(line.modelData.id)
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: line.modelData.label + ": " + keysText.text
                    Accessible.onPressAction: root.listen(line.modelData.id)
                }
            }
        }
    }
}
