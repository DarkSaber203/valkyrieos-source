import QtQuick
import QtQuick.Window
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// Right-click menus in the ValkyrieOS style. Open with show(entries, item, x, y); each entry is
// { text, icon, run, danger, enabled } or { separator: true }. The menu is a window of its own,
// so it can reach outside the taskbar.
Menu {
    id: menu
    required property var shell
    property var entries: []

    popupType: Popup.Window
    padding: 5
    // The list does not report its items' widths, so the widest label is measured: a long one
    // ("Stop keeping above other windows") would otherwise be cut off at 220.
    property real widestLabel: 0
    implicitWidth: Math.max(220, implicitContentWidth + leftPadding + rightPadding,
                            Math.ceil(widestLabel) + 10 + 16 + 10 + 14 + leftPadding + rightPadding + 4)
    TextMetrics {
        id: labelMetrics
        font.family: "Inter"
        font.pixelSize: Math.round(13 * menu.shell.textScale)
    }

    // Qt 6's Wayland integration builds xdg_positioner's anchor_rect from the popup's parent
    // item bounds and ignores the (x, y) passed to popup(item, x, y). Anchoring to a 1x1 item
    // placed at the exact click coordinates makes every right-click menu open at the pointer
    // while still letting Odin flip or slide it to stay on screen.
    property Item anchor: Item { width: 1; height: 1 }

    // Shared by the app menu and the taskbar. The backend resolves the action
    // against the installed launcher when clicked. No command is stored in QML.
    function appShortcuts(id, actions, done) {
        return (actions || []).map(shortcut => {
            const absolute = (shortcut.icon || "").startsWith("/")
            return {
                text: shortcut.name,
                icon: absolute ? "" : (shortcut.icon || "system-run-symbolic"),
                iconSource: absolute ? "file://" + encodeURI(shortcut.icon).replace(/#/g, "%23").replace(/\?/g, "%3F") : "",
                run: () => {
                    menu.shell.launchAction(id, shortcut.id)
                    if (done) done()
                }
            }
        })
    }

    function quietTimers() {
        const durations = [[15, "15 minutes"], [30, "30 minutes"], [60, "1 hour"], [120, "2 hours"], [240, "4 hours"]]
        let items = durations.map(pair => ({
            text: menu.shell.tr(pair[1]), icon: "preferences-system-time-symbolic",
            run: () => menu.shell.quietFor(pair[0])
        }))
        if (menu.shell.quietMinutes > 0) {
            items.push({ separator: true })
            items.push({ text: menu.shell.tr("Cancel timer"), icon: "window-close-symbolic", run: () => menu.shell.quietFor(0) })
        }
        return items
    }

    function show(list, item, x, y) {
        // No separator first, last or twice in a row.
        let clean = []
        for (const entry of list) {
            if (entry.separator && (clean.length === 0 || clean[clean.length - 1].separator))
                continue
            // Each entry carries the look: an item's bindings can run before it can see `menu`.
            clean.push(Object.assign({ shell: menu.shell }, entry))
        }
        while (clean.length && clean[clean.length - 1].separator)
            clean.pop()
        if (clean.length === 0)
            return
        menu.dismiss()
        let widest = 0
        for (const entry of clean) {
            if (entry.separator)
                continue
            labelMetrics.text = menu.shell.tr(entry.text || "")
            widest = Math.max(widest, labelMetrics.advanceWidth)
        }
        menu.widestLabel = widest
        menu.entries = clean
        const root = item && item.Window && item.Window.contentItem ? item.Window.contentItem : null
        if (item && root) {
            const pt = item.mapToItem(root, x, y)
            menu.anchor.parent = root
            menu.anchor.x = Math.max(0, Math.min(root.width - 1, Math.round(pt.x)))
            menu.anchor.y = Math.max(0, Math.min(root.height - 1, Math.round(pt.y)))
            menu.popup(menu.anchor, 0, 0)
        } else {
            menu.popup(item, x, y)
        }
    }

    background: Rectangle {
        implicitWidth: 220
        color: menu.shell.panel
        radius: 12
        border.width: menu.shell.contrast ? 2 : 1
        border.color: menu.shell.contrast ? menu.shell.text : menu.shell.alpha(menu.shell.accent, 0.35)
    }

    Instantiator {
        model: menu.entries
        delegate: MenuItem {
            id: line
            required property var modelData
            // From the entry, not from `menu`: the Instantiator runs an item's bindings before the
            // item can see `menu` ("Cannot read property 'shell' of null").
            readonly property var look: modelData.shell
            readonly property bool separator: modelData.separator === true
            readonly property bool danger: modelData.danger === true
            readonly property color ink: !enabled ? line.look.alpha(line.look.dim, 0.45)
                : danger ? "#E0868E" : line.look.text
            enabled: !separator && modelData.enabled !== false
            text: separator ? "" : line.look.tr(modelData.text)
            height: separator ? 9 : implicitHeight
            leftPadding: 10
            rightPadding: 14
            topPadding: separator ? 4 : 6
            bottomPadding: separator ? 4 : 6
            contentItem: Item {
                implicitHeight: line.separator ? 1 : 20
                implicitWidth: row.implicitWidth
                Rectangle {
                    visible: line.separator
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    height: 1
                    color: line.look.border
                }
                Row {
                    id: row
                    visible: !line.separator
                    spacing: 10
                    anchors.verticalCenter: parent.verticalCenter
                    IconImage {
                        name: line.modelData.icon || ""
                        source: line.modelData.iconSource || ""
                        visible: name !== "" || source.toString() !== ""
                        sourceSize: Qt.size(16, 16)
                        width: 16
                        height: 16
                        color: line.ink
                        anchors.verticalCenter: parent.verticalCenter
                    }
                    Text {
                        text: line.text
                        textFormat: Text.PlainText
                        color: line.ink
                        font.pixelSize: Math.round(13 * line.look.textScale)
                        font.family: "Inter"
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }
            }
            background: Rectangle {
                radius: 8
                color: !line.highlighted || line.separator ? "transparent"
                    : line.danger ? line.look.alpha("#BF616A", 0.28) : line.look.alpha(line.look.accent, 0.18)
            }
            onTriggered: {
                const run = modelData.run
                // After the menu has gone, so the action may change what it hung from.
                if (run)
                    Qt.callLater(run)
            }
        }
        onObjectAdded: (index, object) => menu.insertItem(index, object)
        // takeItem, not removeItem: the Instantiator destroys its own objects, and one destroyed
        // twice runs its bindings with nothing behind them ("Cannot read property 'shell' of null").
        onObjectRemoved: (index, object) => {
            for (let i = 0; i < menu.count; i++) {
                if (menu.itemAt(i) === object) {
                    menu.takeItem(i)
                    break
                }
            }
        }
    }
}
