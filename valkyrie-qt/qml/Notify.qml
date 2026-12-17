import QtQuick
import QtQuick.Window
import QtQml.Models
import org.kde.layershell as LayerShell
import Valkyrie

// The notification service's windows: the pop-ups in a corner of the screen (only while
// there are some) and the notification centre (only while it is open). The root is not an
// item: windows inside an item wait for that item's window to be shown, and there is none.
QtObject {
    id: root

    property Shell theme: Shell { id: look }
    property Connections settingsConnection: Connections {
        target: look
        function onCalendarSecondTimezoneChanged() { notifier.refresh() }
        function onClock24HChanged() { notifier.refresh() }
    }
    property NotifyModel bus: NotifyModel {
        id: notifier
        onPopupsChanged: root.sync(popupList, JSON.parse(popups || "[]"))
        onCornerChanged: {
            look.reload()
            if (popupMaker.active) {
                popupMaker.active = false
                Qt.callLater(() => { popupMaker.active = Qt.binding(() => popupList.count > 0) })
            }
        }
        onCentreChanged: {
            if (centre) {
                look.reload()
                centreMaker.active = true
            } else if (root.centreObject) {
                root.centreObject.close()
            }
        }
    }
    readonly property var history: JSON.parse(notifier.history || "[]")
    // Keep a dynamic reference: Instantiator.object is QObject to the linter, while the
    // actual delegate is a Window with close().
    property var centreObject: null

    // Lists that change in place, so a pop-up keeps its countdown and the centre its scroll
    // when something else arrives.
    property ListModel shownList: ListModel { id: popupList }
    function flat(item) {
        let copy = Object.assign({}, item)
        copy.actionsJson = JSON.stringify(item.actions || [])
        delete copy.actions
        return copy
    }
    function sync(list, items) {
        const ids = items.map(i => i.id)
        for (let i = list.count - 1; i >= 0; i--)
            if (!ids.includes(list.get(i).id))
                list.remove(i)
        for (let i = 0; i < items.length; i++) {
            const item = flat(items[i])
            if (i < list.count && list.get(i).id === item.id) {
                list.set(i, item)
                continue
            }
            let at = -1
            for (let j = i + 1; j < list.count; j++)
                if (list.get(j).id === item.id) { at = j; break }
            if (at >= 0) {
                list.move(at, i, 1)
                list.set(i, item)
            } else {
                list.insert(i, item)
            }
        }
    }

    // "5 min ago" stays true, and the centre finds the clock again, while it is open.
    property Timer ticking: Timer {
        interval: 30000; repeat: true; running: centreMaker.active; onTriggered: notifier.refresh()
    }
    // Calendar preferences and theme changes can be made from Settings while the centre stays open.
    property Timer settingsTimer: Timer {
        interval: 500; repeat: true; running: centreMaker.active; onTriggered: look.reload()
    }

    property Instantiator popupWindow: Instantiator {
        id: popupMaker
        active: popupList.count > 0
        delegate: Window {
            id: corner
            readonly property string at: notifier.corner
            readonly property bool atTop: !at.startsWith("bottom")
            readonly property bool atLeft: at.endsWith("left")
            color: "transparent"
            width: 360
            height: Math.max(1, cards.implicitHeight)
            visible: true

            LayerShell.Window.scope: "valkyrie-notify"
            LayerShell.Window.layer: LayerShell.Window.LayerOverlay
            LayerShell.Window.anchors: (atTop ? LayerShell.Window.AnchorTop : LayerShell.Window.AnchorBottom)
                                       | (atLeft ? LayerShell.Window.AnchorLeft : LayerShell.Window.AnchorRight)
            // 0 (not -1) lets Odin offset bottom-anchored pop-ups cleanly above the taskbar.
            LayerShell.Window.exclusionZone: 0
            LayerShell.Window.margins.top: 10
            LayerShell.Window.margins.bottom: 10
            LayerShell.Window.margins.left: 10
            LayerShell.Window.margins.right: 10
            LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

            ValkyrieMenu { id: popupMenu; shell: look }

            Column {
                id: cards
                width: parent.width
                spacing: 8
                Repeater {
                    model: popupList
                    delegate: NoticeCard {
                        id: card
                        required property var model
                        width: cards.width
                        shell: look
                        popup: true
                        notice: model
                        // Milliseconds left; time stands still while the pointer or a menu is on it.
                        // Reset whenever the notification's content or timeout is replaced in place.
                        property int remaining: model.timeout
                        readonly property string stamp: (model.summary || "") + "\0" + (model.body || "") + "\0" + (model.timeout || 0)
                        onStampChanged: remaining = model.timeout
                        Timer {
                            interval: 200
                            repeat: true
                            running: card.model.timeout > 0 && !card.hovered && !popupMenu.visible
                            onTriggered: {
                                card.remaining -= interval
                                if (card.remaining <= 0)
                                    notifier.expire(card.model.id)
                            }
                        }
                        onDismissed: notifier.dismiss(model.id)
                        onActivated: {
                            if (model.clickable)
                                notifier.invoke(model.id, "default")
                            notifier.dismiss(model.id)
                        }
                        onAction: (key) => { notifier.invoke(model.id, key); notifier.dismiss(model.id) }
                        onMenu: (x, y) => {
                            const id = model.id
                            popupMenu.show([
                                { text: look.tr("Dismiss"), icon: "window-close-symbolic", run: () => notifier.dismiss(id) },
                                { text: look.tr("Remove from history"), icon: "edit-delete-symbolic", run: () => notifier.remove(id) },
                                { text: look.tr("Block alerts from this app"), icon: "valkyrie-bell-off-symbolic",
                                  run: () => { notifier.blockApp(id, true); notifier.dismiss(id) } },
                                { separator: true },
                                { text: look.tr("Open notification centre"), icon: "valkyrie-bell-symbolic", run: () => notifier.openCentre() },
                                { text: look.tr("Do not disturb"), icon: "valkyrie-bell-off-symbolic", run: () => notifier.setDoNotDisturb(true) },
                            ], card, x, y)
                        }
                        // Slides in from its side.
                        opacity: 0
                        transform: Translate { id: slide; x: corner.atLeft ? -24 : 24 }
                        Component.onCompleted: arrive.start()
                        ParallelAnimation {
                            id: arrive
                            NumberAnimation { target: card; property: "opacity"; to: 1; duration: 200 }
                            NumberAnimation { target: slide; property: "x"; to: 0; duration: 220; easing.type: Easing.OutCubic }
                        }
                    }
                }
            }
        }
    }

    // Here, not in the centre: turning the maker off destroys the centre and its context.
    function centreGone() {
        centreMaker.active = false
        // Opened again while it was going away.
        if (notifier.centre)
            Qt.callLater(() => centreMaker.active = true)
    }

    property Instantiator centreWindow: Instantiator {
        id: centreMaker
        active: false
        onObjectAdded: (index, object) => root.centreObject = object
        onObjectRemoved: (index, object) => { if (root.centreObject === object) root.centreObject = null }
        delegate: NoticeCentre {
            shell: look
            service: notifier
            updateList: (list, items) => root.sync(list, items)
            history: root.history
            onDismissing: notifier.closeCentre()
            onFinished: root.centreGone()
        }
    }
}
