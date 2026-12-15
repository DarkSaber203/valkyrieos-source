import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import org.kde.layershell as LayerShell
import Valkyrie

// Quick Search (Super+K): apps, open windows, Settings pages, files, calculator, conversions,
// `>` commands, web addresses, and DuckDuckGo. Up/Down move, Enter opens, Escape closes.
Window {
    id: win
    color: "transparent"
    visible: true

    LayerShell.Window.scope: "valkyrie-search"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

    Shell { id: look }
    SearchModel {
        id: finder
        onClosingChanged: if (closing) win.close()
        onHitsChanged: {
            const list = JSON.parse(hits || "[]")
            if (list.length === 0)
                win.selected = -1
            else if (win.selected < 0 || win.selected >= list.length)
                win.selected = 0
        }
    }

    function tr(text) { return look.tr(text) }

    readonly property var hitList: JSON.parse(finder.hits || "[]")
    property int selected: hitList.length > 0 ? 0 : -1
    property bool shown: false
    property bool leaving: false
    onFrameSwapped: if (!shown && !leaving) shown = true

    function close() {
        if (leaving)
            return
        leaving = true
        shown = false
        quitting.start()
    }
    Timer { id: quitting; interval: 170; onTriggered: Qt.quit() }

    function step(delta) {
        const n = hitList.length
        if (n === 0)
            return
        selected = ((selected < 0 ? (delta > 0 ? -1 : 0) : selected) + delta + n) % n
        resultsView.positionViewAtIndex(selected, ListView.Contain)
    }

    function activate(index) {
        if (index >= 0 && finder.open(index))
            win.close()
    }

    Shortcut { sequence: "Escape"; onActivated: win.close() }
    Shortcut { sequence: "Down"; onActivated: win.step(1) }
    Shortcut { sequence: "Up"; onActivated: win.step(-1) }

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
        width: Math.min(640, Math.max(360, win.width - 48))
        y: Math.min(140, Math.max(32, Math.round(win.height * 0.16)))
        anchors.horizontalCenter: parent.horizontalCenter
        implicitHeight: body.implicitHeight + 28
        height: Math.min(implicitHeight, win.height - y - 48)
        radius: 20
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.32)
        scale: win.shown ? 1 : 0.93
        opacity: win.shown ? 1 : 0
        Behavior on scale {
            NumberAnimation { duration: win.leaving ? 170 : 200; easing.type: win.leaving ? Easing.InCubic : Easing.OutCubic }
        }
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 170 : 150 } }

        MouseArea { anchors.fill: parent }

        ColumnLayout {
            id: body
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 14
            spacing: 8

            SettingsField {
                id: queryField
                Layout.fillWidth: true
                Layout.preferredHeight: 42
                shell: look
                font.pixelSize: Math.round(15 * look.textScale)
                placeholderText: win.tr("Search, calculate, convert, or type > to run")
                onTextChanged: {
                    win.selected = 0
                    finder.query(text)
                }
                onAccepted: win.activate(win.selected)
                Component.onCompleted: forceActiveFocus()
            }

            ListView {
                id: resultsView
                visible: win.hitList.length > 0
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(420, contentHeight)
                clip: true
                spacing: 4
                model: win.hitList
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                delegate: Rectangle {
                    id: rowItem
                    required property var modelData
                    required property int index
                    readonly property bool isSelected: index === win.selected
                    width: resultsView.width
                    height: (modelData.detail || "") !== "" ? 50 : 40
                    radius: 10
                    color: isSelected ? look.alpha(look.accent, 0.24)
                        : rowArea.containsMouse ? look.alpha(look.raised, 0.85)
                        : "transparent"
                    border.width: isSelected ? 1 : 0
                    border.color: look.alpha(look.accent, 0.55)

                    MouseArea {
                        id: rowArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: win.selected = rowItem.index
                        onClicked: win.activate(rowItem.index)
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 12
                        spacing: 12

                        StoreIcon {
                            icon: rowItem.modelData.icon || "application-x-executable"
                            size: 28
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 28
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 1
                            Text {
                                Layout.fillWidth: true
                                text: rowItem.modelData.title || ""
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                font.weight: rowItem.isSelected ? Font.DemiBold : Font.Normal
                                elide: Text.ElideRight
                            }
                            Text {
                                visible: (rowItem.modelData.detail || "") !== ""
                                Layout.fillWidth: true
                                text: rowItem.modelData.detail || ""
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(11 * look.textScale)
                                elide: Text.ElideRight
                            }
                        }

                        Text {
                            visible: (rowItem.modelData.group || "") !== ""
                            text: rowItem.modelData.group || ""
                            color: look.accent
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * look.textScale)
                            font.weight: Font.Bold
                        }
                    }
                }
            }
        }
    }
}
