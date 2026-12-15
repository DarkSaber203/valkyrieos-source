import QtQuick
import QtQuick.Window
import org.kde.layershell as LayerShell

// A panel that grows out of a taskbar button and goes back into it on closing: the window
// covers the screen, so a click outside the panel closes it, as do Escape and close().
// `spot` is the button's place from the taskbar ({left, right, above}), `fromEnd` lines the
// panel up with the button's right edge instead of its left. Put the content inside.
Window {
    id: win
    required property var shell
    property string scope: ""
    property string spot: ""
    property bool fromEnd: false
    property bool dim: false
    property bool keyboard: true
    property bool pinned: false
    property int panelWidth: 340
    property int panelHeight: 300
    property int panelRadius: 18
    // The notification centre lives in a service that keeps running: it only says it is done.
    property bool quits: true
    signal finished()
    // The panel has started to close (a click outside, Escape or close()).
    signal dismissing()
    default property alias content: panel.data
    readonly property alias panel: panel

    color: "transparent"
    visible: true

    LayerShell.Window.scope: scope
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: win.pinned
        ? (LayerShell.Window.AnchorBottom | (win.fromEnd ? LayerShell.Window.AnchorRight : LayerShell.Window.AnchorLeft))
        : (LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
           | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight)
    LayerShell.Window.margins.bottom: win.pinned ? (win.gap + (win.place ? win.place.above : 64)) : 0
    LayerShell.Window.margins.right: win.pinned && win.fromEnd ? (win.place ? win.place.right : 12) : 0
    LayerShell.Window.margins.left: win.pinned && !win.fromEnd ? (win.place ? win.place.left : 12) : 0
    LayerShell.Window.exclusionZone: win.pinned ? 0 : -1
    LayerShell.Window.keyboardInteractivity: win.pinned
        ? LayerShell.Window.KeyboardInteractivityOnDemand
        : (keyboard ? LayerShell.Window.KeyboardInteractivityExclusive
                    : LayerShell.Window.KeyboardInteractivityOnDemand)
    width: win.pinned ? win.panelWidth : Screen.width
    height: win.pinned ? Math.min(win.panelHeight, Math.max(200, Screen.height - 84)) : Screen.height

    readonly property int gap: 8
    readonly property var place: spot ? JSON.parse(spot) : null

    // Grows in immediately on creation; shrinks back cleanly on closing.
    property bool shown: false
    property bool leaving: false
    Component.onCompleted: Qt.callLater(() => { if (!leaving) shown = true })

    function close() {
        if (leaving)
            return
        leaving = true
        shown = false
        dismissing()
        quitting.start()
    }
    Timer { id: quitting; interval: 110; onTriggered: win.quits ? Qt.quit() : win.finished() }
    Shortcut { sequence: "Escape"; onActivated: win.close() }

    Rectangle {
        visible: !win.pinned
        anchors.fill: parent
        color: win.dim ? "#8C05060A" : "transparent"
        opacity: win.shown ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 100 : 120 } }
        MouseArea { anchors.fill: parent; enabled: !win.pinned; onClicked: win.close() }
    }

    Rectangle {
        id: panel
        clip: true
        width: win.panelWidth
        height: Math.min(win.panelHeight, Math.max(200, (win.pinned ? Screen.height : win.height) - 84))
        // Without the taskbar's word on where its buttons are: the bottom corner on that side.
        x: win.pinned ? 0 : Math.max(8, Math.min(win.width - width - 8,
            win.fromEnd ? win.width - (win.place ? win.place.right : 12) - width
                        : (win.place ? win.place.left : 12)))
        y: win.pinned ? 0 : Math.max(8, win.height - win.gap - (win.place ? win.place.above : 64) - height)
        radius: win.panelRadius
        color: win.shell.alpha(win.shell.bg, win.shell.windowOpacity)
        border.width: win.shell.contrast ? 2 : 1
        border.color: win.shell.contrast ? win.shell.text : win.shell.alpha(win.shell.accent, 0.30)
        transformOrigin: win.fromEnd ? Item.BottomRight : Item.BottomLeft
        scale: win.shown ? 1 : 0.94
        opacity: win.shown ? 1 : 0
        Behavior on scale {
            NumberAnimation { duration: win.leaving ? 100 : 130; easing.type: win.leaving ? Easing.InCubic : Easing.OutCubic }
        }
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 100 : 110 } }
        // Clicks on the panel itself do not reach the screen behind.
        MouseArea { anchors.fill: parent }
    }
}
