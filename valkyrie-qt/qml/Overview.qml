import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import org.kde.layershell as LayerShell
import Valkyrie

// Workspace overview (Super+W): four workspaces and the windows on each, plus minimized windows.
// Click a workspace to switch, a window to focus, right-click a window to move or close it.
Window {
    id: win
    color: "transparent"
    visible: true

    LayerShell.Window.scope: "valkyrie-launcher"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

    Shell { id: look }
    OverviewModel {
        id: ov
        onClosingChanged: if (closing) win.close()
    }
    ValkyrieMenu { id: menu; shell: look }

    function tr(text) { return look.tr(text) }

    readonly property var workspaceList: JSON.parse(ov.workspaces || "[]")
    readonly property var minimizedList: JSON.parse(ov.minimized || "[]")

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

    function openWindowMenu(item, w, x, y) {
        const entries = []
        if (w.workspace > 0) {
            for (let n = 1; n <= 4; n++) {
                if (n !== w.workspace) {
                    const target = n
                    entries.push({
                        text: win.tr("Move to workspace") + " " + target,
                        icon: "go-next-symbolic",
                        run: () => ov.sendTo(w.id, target)
                    })
                }
            }
        }
        if (w.workspace > 0)
            entries.push({ separator: true })
        entries.push({
            text: w.allWorkspaces ? win.tr("Show only on this workspace") : win.tr("Show on all workspaces"),
            icon: "view-grid-symbolic",
            run: () => { ov.toggleAllWorkspaces(w.id); win.close() }
        })
        entries.push({ separator: true })
        entries.push({
            text: w.alwaysOnTop ? win.tr("Stop keeping above other windows") : win.tr("Keep above other windows"),
            icon: "go-top-symbolic",
            run: () => { ov.toggleAlwaysOnTop(w.id); win.close() }
        })
        entries.push({ separator: true })
        entries.push({
            text: win.tr("Close window"),
            icon: "window-close-symbolic",
            danger: true,
            run: () => { ov.closeWindow(w.id); win.close() }
        })
        menu.show(entries, item, x, y)
    }

    Shortcut { sequence: "Escape"; onActivated: win.close() }
    Shortcut { sequence: "1"; onActivated: { ov.goTo(1); win.close() } }
    Shortcut { sequence: "2"; onActivated: { ov.goTo(2); win.close() } }
    Shortcut { sequence: "3"; onActivated: { ov.goTo(3); win.close() } }
    Shortcut { sequence: "4"; onActivated: { ov.goTo(4); win.close() } }

    Timer {
        interval: 100
        running: !ov.thumbnailsReady
        repeat: true
        onTriggered: ov.poll()
    }

    // Scrim
    Rectangle {
        anchors.fill: parent
        color: "#8C05060A"
        opacity: win.shown ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 170 : 200 } }
        MouseArea { anchors.fill: parent; onClicked: win.close() }
    }

    component WindowPill: Rectangle {
        id: pill
        required property var winData
        Layout.fillWidth: true
        implicitHeight: 48
        implicitWidth: 200
        radius: 10
        color: pillArea.containsMouse ? look.alpha(look.accent, 0.22)
            : winData.focused ? look.alpha(look.accent, 0.14)
            : look.alpha(look.raised, 0.72)
        border.width: winData.focused ? 1 : 0
        border.color: look.alpha(look.accent, 0.55)

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: 8
            StoreIcon {
                icon: pill.winData.icon || ""
                visible: thumb.status !== Image.Ready
                size: 18
                Layout.preferredWidth: 18
                Layout.preferredHeight: 18
            }
            Image {
                id: thumb
                source: pill.winData.thumb || ""
                visible: status === Image.Ready
                sourceSize.width: 112
                sourceSize.height: 68
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                smooth: true
                Layout.preferredWidth: 56
                Layout.preferredHeight: 34
            }
            Text {
                Layout.fillWidth: true
                text: pill.winData.name || ""
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                elide: Text.ElideRight
            }
        }
        MouseArea {
            id: pillArea
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            cursorShape: Qt.PointingHandCursor
            onClicked: (mouse) => {
                if (mouse.button === Qt.RightButton)
                    win.openWindowMenu(pill, pill.winData, mouse.x, mouse.y)
                else {
                    ov.focus(pill.winData.id)
                    win.close()
                }
            }
        }
    }

    Rectangle {
        id: panel
        width: Math.min(960, Math.max(420, win.width - 48))
        implicitHeight: body.implicitHeight + 36
        height: Math.min(implicitHeight, win.height - 64)
        anchors.centerIn: parent
        radius: 20
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
        scale: win.shown ? 1 : 0.92
        opacity: win.shown ? 1 : 0
        Behavior on scale {
            NumberAnimation { duration: win.leaving ? 170 : 220; easing.type: win.leaving ? Easing.InCubic : Easing.OutCubic }
        }
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 170 : 160 } }

        MouseArea { anchors.fill: parent }

        ColumnLayout {
            id: body
            anchors.fill: parent
            anchors.margins: 18
            spacing: 12

            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                uniformCellSizes: true

                Repeater {
                    model: win.workspaceList
                    delegate: Rectangle {
                        id: card
                        required property var modelData
                        readonly property bool isCurrent: modelData.number === ov.current
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignTop
                        implicitHeight: Math.max(150, cardCol.implicitHeight + 24)
                        radius: 14
                        color: look.alpha(look.panel, 0.85)
                        border.width: isCurrent ? 2 : 1
                        border.color: isCurrent ? look.accent : look.alpha(look.border, 0.9)

                        ColumnLayout {
                            id: cardCol
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 12
                            spacing: 6

                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 32
                                radius: 10
                                color: wsArea.containsMouse ? look.alpha(look.accent, 0.24)
                                    : card.isCurrent ? look.alpha(look.accent, 0.16)
                                    : look.alpha(look.raised, 0.7)
                                Text {
                                    anchors.centerIn: parent
                                    text: win.tr("Workspace") + " " + card.modelData.number
                                    color: card.isCurrent ? look.accent : look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(13 * look.textScale)
                                    font.weight: Font.DemiBold
                                }
                                MouseArea {
                                    id: wsArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: { ov.goTo(card.modelData.number); win.close() }
                                }
                            }

                            Text {
                                visible: card.modelData.windows.length === 0
                                Layout.fillWidth: true
                                Layout.topMargin: 18
                                horizontalAlignment: Text.AlignHCenter
                                text: win.tr("Empty")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }

                            Repeater {
                                model: card.modelData.windows
                                delegate: WindowPill {
                                    required property var modelData
                                    winData: modelData
                                }
                            }
                        }
                    }
                }
            }

            // Minimized windows row
            ColumnLayout {
                visible: win.minimizedList.length > 0
                Layout.fillWidth: true
                spacing: 6

                Text {
                    text: win.tr("Minimized")
                    color: look.accent
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * look.textScale)
                    font.weight: Font.Bold
                }

                Flow {
                    Layout.fillWidth: true
                    spacing: 8
                    Repeater {
                        model: win.minimizedList
                        delegate: WindowPill {
                            required property var modelData
                            winData: modelData
                            width: 210
                        }
                    }
                }
            }

            Text {
                Layout.fillWidth: true
                text: win.tr("Super + 1–4 switches workspace, Super + Shift + 1–4 sends the front window there.")
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                wrapMode: Text.WordWrap
            }
        }
    }
}
