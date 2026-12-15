import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import org.kde.layershell as LayerShell
import Valkyrie

// Alt+Tab window switcher. Odin owns keyboard input and writes odin-switcher + thumbnails;
// this stays invisible for 120 ms so a quick Alt+Tab tap never flickers.
Window {
    id: win
    color: "transparent"
    visible: false

    LayerShell.Window.scope: "valkyrie-switcher"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    Shell { id: look }
    SwitcherModel {
        id: switcher
        onClosingChanged: if (closing) win.finish()
        onSelectedIndexChanged: list.positionViewAtIndex(selectedIndex, ListView.Contain)
    }

    readonly property var cardList: JSON.parse(switcher.cards || "[]")
    property bool shown: false

    function finish() {
        switcher.cleanup()
        Qt.quit()
    }

    // Show after 120 ms so quick Alt+Tab taps do not flicker.
    Timer {
        interval: 120
        running: true
        repeat: false
        onTriggered: {
            if (!switcher.closing) {
                win.visible = true
                win.shown = true
            }
        }
    }

    // Poll Odin's odin-switcher and thumbnails every 40 ms.
    Timer {
        interval: 40
        running: true
        repeat: true
        onTriggered: switcher.poll()
    }

    // Clicking outside cancels the switcher.
    MouseArea {
        anchors.fill: parent
        onClicked: switcher.cancel()
    }

    Rectangle {
        id: panel
        readonly property int idealWidth: Math.max(260, win.cardList.length * 246 + 24)
        width: Math.min(idealWidth, Math.max(400, win.width - 100))
        height: 236
        anchors.centerIn: parent
        radius: 20
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.32)
        scale: win.shown ? 1 : 0.93
        opacity: win.shown ? 1 : 0
        Behavior on scale { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Behavior on opacity { NumberAnimation { duration: 140 } }

        MouseArea { anchors.fill: parent }

        ListView {
            id: list
            anchors.fill: parent
            anchors.margins: 14
            orientation: ListView.Horizontal
            spacing: 10
            clip: true
            model: win.cardList
            boundsBehavior: Flickable.StopAtBounds

            delegate: Rectangle {
                id: card
                required property var modelData
                readonly property bool isSelected: modelData.id === switcher.selectedId
                width: 236
                height: list.height
                radius: 14
                color: isSelected ? look.alpha(look.accent, 0.22)
                    : cardArea.containsMouse ? look.alpha(look.raised, 0.9)
                    : look.alpha(look.panel, 0.75)
                border.width: isSelected ? 2 : 1
                border.color: isSelected ? look.accent : look.alpha(look.border, 0.8)

                MouseArea {
                    id: cardArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: switcher.commit(card.modelData.id)
                }

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 6

                    // Window thumbnail or fallback app icon
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 140
                        radius: 10
                        color: look.alpha(look.raised, 0.6)
                        clip: true

                        Image {
                            id: thumbImg
                            anchors.fill: parent
                            anchors.margins: 4
                            visible: card.modelData.thumb !== "" && status === Image.Ready
                            source: Qt.url(card.modelData.thumb || "")
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            smooth: true
                            mipmap: true
                        }

                        StoreIcon {
                            anchors.centerIn: parent
                            visible: !thumbImg.visible
                            icon: card.modelData.icon || ""
                            size: 64
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6
                        StoreIcon {
                            icon: card.modelData.icon || ""
                            size: 18
                            Layout.preferredWidth: 18
                            Layout.preferredHeight: 18
                        }
                        Text {
                            Layout.fillWidth: true
                            text: card.modelData.name || ""
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                            font.weight: card.isSelected ? Font.DemiBold : Font.Normal
                            elide: Text.ElideRight
                        }
                    }

                    Text {
                        visible: (card.modelData.note || "") !== ""
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        text: card.modelData.note || ""
                        color: look.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(11 * look.textScale)
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }
}
