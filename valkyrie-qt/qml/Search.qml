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

    readonly property var scopes: [
        ["", "All"], ["app", "Apps"], ["action", "Actions"], ["file", "Files"],
        ["type", "File type"], ["window", "Windows"], ["settings", "Settings"]
    ]
    readonly property string scope: {
        const prefix = queryField.text.trim().split(":", 1)[0].toLowerCase()
        return queryField.text.includes(":") && scopes.some(s => s[0] === prefix) ? prefix : ""
    }
    function chooseScope(prefix) {
        const text = queryField.text
        const words = scope ? text.slice(text.indexOf(":") + 1).trimStart() : text
        queryField.text = (prefix ? prefix + ": " : "") + words
        queryField.cursorPosition = queryField.text.length
        queryField.forceActiveFocus()
    }
    ValkyrieMenu { id: menu; shell: look }
    TextEdit { id: pathBuffer; visible: false }
    function showActions(index, anchor, x, y) {
        const item = hitList[index]
        if (!item) return
        let actions = [{ text: "Open", icon: "document-open-symbolic", run: () => activate(index) }]
        if (item.file) {
            actions.push({text: "Show in Files", icon: "folder-open-symbolic", run: () => {
                look.run("valkyrie-files", item.file)
                win.close()
            }})
            actions.push({text: "Copy path", icon: "edit-copy-symbolic", run: () => {
                pathBuffer.text = item.file
                pathBuffer.selectAll()
                pathBuffer.copy()
            }})
        } else if (item.app) {
            actions.push(...menu.appShortcuts(item.app.id, item.app.actions, () => win.close()))
        } else {
            return
        }
        menu.show(actions, anchor, x, y)
    }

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

    Shortcut { sequence: "Escape"; enabled: !menu.visible; onActivated: win.close() }
    Shortcut { sequence: "Down"; enabled: !menu.visible; onActivated: win.step(1) }
    Shortcut { sequence: "Up"; enabled: !menu.visible; onActivated: win.step(-1) }
    Shortcut { sequence: "Shift+F10"; onActivated: win.showActions(win.selected, queryField, 12, queryField.height) }
    Shortcut { sequence: "Alt+Return"; onActivated: {
        const hit = win.hitList[win.selected]
        if (hit && hit.file) {
            look.run("valkyrie-files", hit.file)
            win.close()
        }
    } }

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
                    resultsView.positionViewAtBeginning()
                }
                onAccepted: win.activate(win.selected)
                Component.onCompleted: forceActiveFocus()
            }

            Flow {
                id: filters
                Layout.fillWidth: true
                spacing: 3
                Repeater {
                    model: win.scopes
                    delegate: PanelButton {
                        required property var modelData
                        shell: look
                        text: win.tr(modelData[1])
                        active: win.scope === modelData[0]
                        onClicked: win.chooseScope(modelData[0])
                    }
                }
            }
            Text {
                Layout.fillWidth: true
                visible: !win.hitList.length && (finder.searching || win.scope !== "")
                text: finder.searching ? win.tr("Looking for files…")
                    : win.scope === "type" ? win.tr("Enter an extension or file type, such as pdf, .mkv or image/png.")
                    : win.scope === "file" && queryField.text.trim().endsWith(":") ? win.tr("Type a file or folder name to search your home folder.")
                    : win.tr("No matches")
                color: look.dim
                wrapMode: Text.WordWrap
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                horizontalAlignment: Text.AlignHCenter
            }
            ListView {
                id: resultsView
                visible: win.hitList.length > 0
                Layout.fillWidth: true
                Layout.preferredHeight: Math.max(0, Math.min(420, contentHeight, win.height - panel.y - 136 - filters.implicitHeight))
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
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        cursorShape: Qt.PointingHandCursor
                        onEntered: win.selected = rowItem.index
                        onClicked: mouse => {
                            if (mouse.button === Qt.RightButton)
                                win.showActions(rowItem.index, rowItem, mouse.x, mouse.y)
                            else
                                win.activate(rowItem.index)
                        }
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
                                textFormat: Text.PlainText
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
                                textFormat: Text.PlainText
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
