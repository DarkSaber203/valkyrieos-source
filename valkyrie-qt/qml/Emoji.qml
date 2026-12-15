import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import org.kde.layershell as LayerShell
import Valkyrie

// Emoji and symbols (Super+.). Search in English and the desktop's language, browse groups or
// recent emoji, pick skin tone, navigate with arrows and press Enter (or click) to insert.
Window {
    id: win
    color: "transparent"
    visible: true

    LayerShell.Window.scope: "valkyrie-emoji"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

    Shell { id: look }
    EmojiModel {
        id: picker
        onClosingChanged: if (closing) win.close()
        onCellsChanged: {
            win.selected = 0
            grid.positionViewAtBeginning()
        }
    }

    function tr(text) { return look.tr(text) }

    readonly property int columns: 9
    readonly property var groupList: JSON.parse(picker.groups || "[]")
    readonly property var cellList: JSON.parse(picker.cells || "[]")
    property int selected: 0
    property bool shown: false
    property bool leaving: false
    onFrameSwapped: if (!shown && !leaving) shown = true

    readonly property var currentCell: (selected >= 0 && selected < cellList.length) ? cellList[selected] : null

    function close() {
        if (leaving)
            return
        leaving = true
        shown = false
        quitting.start()
    }
    Timer { id: quitting; interval: 170; onTriggered: Qt.quit() }

    function moveBy(delta) {
        if (cellList.length === 0)
            return
        selected = Math.max(0, Math.min(cellList.length - 1, selected + delta))
        grid.positionViewAtIndex(selected, GridView.Contain)
    }

    function pick(glyph) {
        if (!glyph)
            return
        // Hide immediately so the previously focused window gets keyboard focus before paste.
        win.visible = false
        picker.insert(glyph)
    }

    Shortcut { sequence: "Escape"; onActivated: win.close() }
    Shortcut { sequence: "Left"; onActivated: win.moveBy(-1) }
    Shortcut { sequence: "Right"; onActivated: win.moveBy(1) }
    Shortcut { sequence: "Up"; onActivated: win.moveBy(-win.columns) }
    Shortcut { sequence: "Down"; onActivated: win.moveBy(win.columns) }

    // Scrim
    Rectangle {
        anchors.fill: parent
        color: "#8C05060A"
        opacity: win.shown ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 170 : 200 } }
        MouseArea { anchors.fill: parent; onClicked: win.close() }
    }

    Rectangle {
        id: panel
        width: 492
        height: 480
        anchors.centerIn: parent
        radius: 20
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.32)
        scale: win.shown ? 1 : 0.92
        opacity: win.shown ? 1 : 0
        Behavior on scale {
            NumberAnimation { duration: win.leaving ? 170 : 210; easing.type: win.leaving ? Easing.InCubic : Easing.OutCubic }
        }
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 170 : 160 } }

        MouseArea { anchors.fill: parent }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 14
            spacing: 8

            SettingsField {
                id: searchBox
                Layout.fillWidth: true
                shell: look
                placeholderText: win.tr("Search emoji")
                onTextChanged: picker.query(text)
                onAccepted: if (win.currentCell) win.pick(win.currentCell.glyph)
                Component.onCompleted: forceActiveFocus()
            }

            // Group tabs + Recent
            RowLayout {
                Layout.fillWidth: true
                spacing: 4
                Repeater {
                    model: win.groupList
                    delegate: Rectangle {
                        id: tab
                        required property var modelData
                        readonly property bool active: searchBox.text.trim() === "" && picker.activeGroup === modelData.id
                        Layout.fillWidth: true
                        Layout.preferredHeight: 34
                        radius: 9
                        color: active ? look.alpha(look.accent, 0.24)
                            : tabArea.containsMouse ? look.alpha(look.raised, 0.85)
                            : "transparent"
                        border.width: active ? 1 : 0
                        border.color: look.alpha(look.accent, 0.55)

                        Text {
                            anchors.centerIn: parent
                            text: tab.modelData.glyph
                            font.pixelSize: 17
                        }
                        MouseArea {
                            id: tabArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                searchBox.text = ""
                                picker.chooseGroup(tab.modelData.id)
                            }
                        }
                        ToolTip.visible: tabArea.containsMouse
                        ToolTip.text: tab.modelData.name
                        ToolTip.delay: 500
                    }
                }
            }

            // Emoji grid
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 12
                color: look.alpha(look.panel, 0.75)
                border.width: 1
                border.color: look.alpha(look.border, 0.8)
                clip: true

                GridView {
                    id: grid
                    anchors.fill: parent
                    anchors.margins: 6
                    clip: true
                    cellWidth: Math.floor(width / win.columns)
                    cellHeight: 46
                    model: win.cellList
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    delegate: Rectangle {
                        id: cell
                        required property var modelData
                        required property int index
                        readonly property bool isSelected: index === win.selected
                        width: grid.cellWidth - 2
                        height: grid.cellHeight - 2
                        radius: 9
                        color: isSelected ? look.alpha(look.accent, 0.25)
                            : cellArea.containsMouse ? look.alpha(look.raised, 0.85)
                            : "transparent"
                        border.width: isSelected ? 1 : 0
                        border.color: look.alpha(look.accent, 0.55)

                        Text {
                            anchors.centerIn: parent
                            text: cell.modelData.glyph
                            font.pixelSize: 24
                        }
                        MouseArea {
                            id: cellArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onEntered: win.selected = cell.index
                            onClicked: win.pick(cell.modelData.glyph)
                        }
                    }
                }

                Text {
                    anchors.centerIn: parent
                    visible: win.cellList.length === 0
                    text: win.tr("Nothing found")
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                }
            }

            // Footer: hovered/selected name + 6 skin tones
            RowLayout {
                Layout.fillWidth: true
                spacing: 6

                Text {
                    Layout.fillWidth: true
                    text: win.currentCell ? (win.currentCell.glyph + "  " + win.currentCell.name) : win.tr("Nothing found")
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * look.textScale)
                    elide: Text.ElideRight
                }

                Repeater {
                    model: ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"]
                    delegate: Rectangle {
                        id: toneBtn
                        required property string modelData
                        required property int index
                        readonly property bool active: picker.tone === index
                        Layout.preferredWidth: 30
                        Layout.preferredHeight: 30
                        radius: 8
                        color: active ? look.alpha(look.accent, 0.24)
                            : toneArea.containsMouse ? look.alpha(look.raised, 0.85)
                            : "transparent"
                        border.width: active ? 1 : 0
                        border.color: look.alpha(look.accent, 0.55)

                        Text {
                            anchors.centerIn: parent
                            text: toneBtn.modelData
                            font.pixelSize: 16
                        }
                        MouseArea {
                            id: toneArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: picker.chooseTone(toneBtn.index)
                        }
                        ToolTip.visible: toneArea.containsMouse
                        ToolTip.text: toneBtn.index === 0 ? win.tr("Default skin tone") : win.tr("Skin tone")
                        ToolTip.delay: 500
                    }
                }
            }
        }
    }
}
