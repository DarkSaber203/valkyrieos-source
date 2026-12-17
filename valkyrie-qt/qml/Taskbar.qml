import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import org.kde.layershell as LayerShell
import Valkyrie

// The taskbar: a floating bar across the bottom of the screen.
Window {
    id: bar

    readonly property int gap: 8
    readonly property int expandedHeight: Math.max(56, look.iconSize + 24)
    readonly property int revealHeight: 3
    property bool autoHideNow: look.dockAutoHide
    property var apps: JSON.parse(model.apps || "[]")
    property var status: JSON.parse(model.status || "{}")
    property var allTrayItems: JSON.parse(tray.items || "[]")
    property var trayModes: JSON.parse(look.trayVisibility || "{}")
    property var trayOrder: JSON.parse(look.trayOrder || "[]")
    property var trayButtons: ({})
    property var trayClicks: ({})
    property alias taskbarModel: model

    color: "transparent"
    title: "Taskbar"
    width: Screen.width - 2 * gap
    height: look.dockAutoHide && autoHideNow ? revealHeight : expandedHeight
    visible: true

    LayerShell.Window.scope: "valkyrie-dock"
    LayerShell.Window.layer: LayerShell.Window.LayerTop
    LayerShell.Window.anchors: LayerShell.Window.AnchorBottom | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.margins.left: gap
    LayerShell.Window.margins.right: gap
    LayerShell.Window.margins.bottom: look.dockAutoHide ? 0 : gap
    LayerShell.Window.exclusionZone: height
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    Shell { id: look }
    HoverHandler {
        id: barHover
        onHoveredChanged: {
            if (hovered) {
                hideTimer.stop()
                bar.autoHideNow = false
            } else if (look.dockAutoHide) {
                hideTimer.restart()
            }
        }
    }
    Timer {
        id: hideTimer
        interval: 900
        onTriggered: {
            if (!look.dockAutoHide || barHover.hovered)
                return
            if (preview.visible || menu.visible || trayPanel.active) {
                restart()
                return
            }
            bar.autoHideNow = true
        }
    }
    TaskbarModel { id: model }
    Tray {
        id: tray
        onMenuReady: (key, json) => {
            const entries = JSON.parse(json).map(line => line.separator ? { separator: true } : {
                text: "    ".repeat(line.depth) + line.label,
                enabled: line.enabled && !line.heading,
                run: () => { trayPanel.close(); tray.choose(key, line.id) },
            })
            const at = bar.trayClicks[key]
            delete bar.trayClicks[key]
            const panel = trayPanel.item
            if (at && at.inPanel) {
                // Asked for from the arrow menu, which may have been closed while the program answered.
                if (panel && !panel.leaving)
                    panel.showMenu(entries, at.x, at.y)
                return
            }
            const button = bar.trayButtons[key] || trayOverflow
            menu.show(entries, button, at ? at.x : button.width / 2, at ? at.y : 0)
        }
    }
    ValkyrieMenu { id: menu; shell: look }
    // The arrow menu: the hidden tray icons with their names, as in Plasma. A left click uses an
    // icon, a right click shows its menu, a click outside (or on the arrow again) closes it. It is
    // a panel like Quick Settings, not a Popup: Wayland places those wherever it likes.
    Loader {
        id: trayPanel
        active: false
        function toggle() {
            if (active) close()
            else active = true
        }
        function close() { if (item) item.close() }
        sourceComponent: PanelWindow {
            id: overflow
            // By key, so the icons stay put while their volume or battery level changes.
            readonly property var keys: bar.overflowTrayKeys === "" ? [] : bar.overflowTrayKeys.split("\n")
            readonly property int columns: Math.max(3, Math.min(4, keys.length))
            shell: look
            scope: "valkyrie-tray"
            title: "Hidden tray icons"
            quits: false
            fromEnd: true
            spot: {
                const at = bar.spot(trayOverflow)
                return JSON.stringify({ left: at[0], right: at[1], above: at[2] })
            }
            panelWidth: columns * 92 + 24
            panelHeight: overflowBody.implicitHeight + 24
            onFinished: trayPanel.active = false
            onKeysChanged: if (keys.length === 0) close()
            function showMenu(list, x, y) { overflowMenu.show(list, overflow.panel, x, y) }

            ValkyrieMenu { id: overflowMenu; shell: look }
            Column {
                id: overflowBody
                x: 12
                y: 12
                width: parent.width - 24
                spacing: 8
                Item {
                    width: parent.width
                    height: 30
                    Text {
                        anchors.left: parent.left
                        anchors.leftMargin: 6
                        anchors.verticalCenter: parent.verticalCenter
                        text: bar.tr("Hidden icons")
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(14 * look.textScale)
                        font.weight: Font.DemiBold
                    }
                    BarButton {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        height: 30
                        shell: look
                        compact: true
                        iconSize: 16
                        iconName: "emblem-system-symbolic"
                        tip: bar.tr("Choose which icons show")
                        onClicked: { overflow.close(); bar.settings("tray") }
                    }
                }
                Grid {
                    columns: overflow.columns
                    Repeater {
                        model: overflow.keys
                        delegate: Rectangle {
                            id: cell
                            required property string modelData
                            readonly property var entry: bar.trayEntry(modelData)
                            width: 92
                            height: 46 + Math.ceil(30 * look.textScale)
                            radius: 12
                            color: cellMouse.containsMouse ? look.alpha(look.accent, cellMouse.pressed ? 0.26 : 0.16) : "transparent"
                            TrayIcon {
                                anchors.horizontalCenter: parent.horizontalCenter
                                y: 10
                                size: 24
                                shell: look
                                name: bar.entryIcon(cell.entry)
                                source: bar.entrySource(cell.entry)
                                fallback: cell.entry.fallback || ""
                            }
                            Text {
                                x: 5
                                y: 40
                                width: parent.width - 10
                                horizontalAlignment: Text.AlignHCenter
                                wrapMode: Text.Wrap
                                maximumLineCount: 2
                                elide: Text.ElideRight
                                text: bar.entryName(cell.entry)
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(11 * look.textScale)
                            }
                            MouseArea {
                                id: cellMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                onClicked: (event) => {
                                    const item = cell.entry
                                    const at = cell.mapToItem(overflow.panel, event.x, event.y)
                                    if (item.app && (item.isMenu || event.button === Qt.RightButton)) {
                                        bar.trayClicks[item.key] = { x: at.x, y: at.y, inPanel: true }
                                        tray.openMenu(item.key)
                                    } else if (event.button === Qt.RightButton) {
                                        overflow.showMenu(bar.entryActions(item.key).map(line => Object.assign({}, line,
                                            { run: () => { overflow.close(); line.run() } })), at.x, at.y)
                                    } else {
                                        overflow.close()
                                        bar.useTrayEntry(item)
                                    }
                                }
                            }
                            Accessible.role: Accessible.Button
                            Accessible.name: bar.entryName(cell.entry)
                        }
                    }
                }
            }
        }
    }

    function settings(page) { look.run("valkyrie-settings", page) }
    function tr(text) { return look.tr(text) }
    function trayMode(key) {
        const mode = trayModes[key]
        return mode === "always" || mode === "hidden" || mode === "disabled" ? mode : "relevant"
    }
    function trayEntryVisible(item) {
        const mode = trayMode(item.setting)
        return mode === "always" || (mode === "relevant" && item.status !== "Passive")
    }
    function systemIconVisible(key, normallyVisible) {
        const mode = trayMode("builtin:" + key)
        if (mode === "hidden" || mode === "disabled")
            return false
        return normallyVisible || mode === "always"
    }
    function trayEntryInOverflow(item) {
        return trayMode(item.setting) !== "disabled" && !trayEntryVisible(item)
    }
    // Every entry, in order: the programs' icons first, then the system's, unless moved in Settings.
    // `setting` is the name its place and visibility are saved under; `key` is how to reach it.
    function allTrayEntries() {
        const system = [
            { key: "builtin:updates", title: "System updates", normally: true },
            { key: "builtin:clipboard", title: "Clipboard", normally: look.showClipboard },
            { key: "builtin:volume", title: "Volume", normally: !!status.volume },
            { key: "builtin:battery", title: "Battery", normally: !!status.battery },
            { key: "builtin:bluetooth", title: "Bluetooth", normally: status.bluetooth === true || status.bluetooth === false },
            { key: "builtin:network", title: "Network",
              normally: status.wifi === true || status.wifi === false || !!status.network },
            { key: "builtin:quick-settings", title: "Quick Settings", normally: true }
        ]
        const list = allTrayItems.map(item => ({
            key: item.key, setting: item.setting, title: item.title || item.setting, app: true, isMenu: item.isMenu,
            iconName: item.iconName, iconSource: item.iconSource || "", fallback: item.fallback || "",
            shown: trayEntryVisible(item), hidden: trayEntryInOverflow(item)
        })).concat(system.map(item => ({
            key: item.key, setting: item.key, title: item.title, app: false,
            shown: systemIconVisible(item.key.slice(8), item.normally), hidden: trayMode(item.key) === "hidden"
        })))
        const place = entry => { const at = trayOrder.indexOf(entry.setting); return at < 0 ? trayOrder.length : at }
        return list.map((entry, at) => ({ entry, at }))
            .sort((a, b) => place(a.entry) - place(b.entry) || a.at - b.at).map(pair => pair.entry)
    }
    property var trayEntries: allTrayEntries()
    // Quick Settings has its own button after the clock.
    readonly property string shownTrayKeys: trayEntries.filter(item => item.shown && item.key !== "builtin:quick-settings")
        .map(item => item.key).join("\n")
    readonly property string overflowTrayKeys: trayEntries.filter(item => item.hidden).map(item => item.key).join("\n")
    function trayEntry(key) { return trayEntries.find(item => item.key === key) || ({ key: "", title: "" }) }

    function entryName(item) { return item.app ? item.title : tr(item.title) }
    function entrySource(item) {
        if (item.app) return item.iconSource || ""
        return item.key === "builtin:updates" ? "file:///usr/share/icons/hicolor/scalable/apps/valkyrieos-logo.svg" : ""
    }
    function entryIcon(item) {
        if (item.app)
            return item.iconName || "application-x-executable"
        const key = item.key
        if (key === "builtin:quick-settings") return "valkyrie-quick-settings-symbolic"
        if (key === "builtin:clipboard") return "edit-paste-symbolic"
        if (key === "builtin:volume") {
            const level = status.volume
            return !level ? "audio-volume-high-symbolic" : level[1] ? "audio-volume-muted-symbolic"
                : level[0] <= 33 ? "audio-volume-low-symbolic" : level[0] <= 66 ? "audio-volume-medium-symbolic" : "audio-volume-high-symbolic"
        }
        if (key === "builtin:battery") {
            const level = status.battery
            if (!level) return "battery-good-symbolic"
            if (level[1]) return "battery-good-charging-symbolic"
            return level[0] <= 15 ? "battery-caution-symbolic" : level[0] <= 40 ? "battery-low-symbolic"
                : level[0] <= 80 ? "battery-good-symbolic" : "battery-full-symbolic"
        }
        if (key === "builtin:bluetooth") return status.bluetooth ? "bluetooth-active-symbolic" : "bluetooth-disabled-symbolic"
        if (key === "builtin:network") {
            const link = status.network || ({ kind: "", signal: 0, connecting: false, internet: "" })
            if (link.kind === "wired")
                return link.connecting ? "network-wired-acquiring-symbolic"
                    : (link.internet === "limited" || link.internet === "offline" || link.internet === "portal")
                        ? "network-wired-no-route-symbolic" : "network-wired-symbolic"
            if (link.kind === "wifi") {
                if (link.connecting) return "network-wireless-acquiring-symbolic"
                if (link.internet === "limited" || link.internet === "offline" || link.internet === "portal") return "network-wireless-no-route-symbolic"
                return link.signal >= 80 ? "network-wireless-signal-excellent-symbolic"
                    : link.signal >= 55 ? "network-wireless-signal-good-symbolic"
                    : link.signal >= 30 ? "network-wireless-signal-ok-symbolic"
                    : link.signal >= 5 ? "network-wireless-signal-weak-symbolic" : "network-wireless-signal-none-symbolic"
            }
            return status.wifi === false ? "network-wireless-disabled-symbolic" : "network-offline-symbolic"
        }
        return item.iconName || "application-x-executable"
    }
    function entryTip(item) {
        if (item.app) return item.title
        const key = item.key
        if (key === "builtin:updates") return model.checkingUpdates ? tr("Checking for updates…")
            : model.updateCount > 0 ? (model.updateCount === 1 ? tr("1 update available") : model.updateCount + " " + tr("updates available"))
            : tr("System is up to date")
        if (key === "builtin:volume") return tr("Volume") + (status.volume ? " " + status.volume[0] + "%" : "")
        if (key === "builtin:battery") return status.battery ? tr("Battery") + " " + status.battery[0] + "%" : tr("Battery")
        if (key === "builtin:bluetooth") return tr(status.bluetooth ? "Bluetooth on" : "Bluetooth off")
        if (key === "builtin:network") {
            const link = status.network || ({ kind: "", name: "", signal: 0, connecting: false, internet: "" })
            if (link.kind === "wired") return tr("Ethernet") + " · " + tr(link.connecting ? "Connecting…" : link.internet === "limited" ? "No internet" : "Connected")
            if (link.kind === "wifi") return (link.name || tr("Wi-Fi")) + " · " + (link.connecting ? tr("Connecting…") : link.signal + "%")
            return tr(status.wifi === false ? "Wi-Fi off" : "Not connected")
        }
        return tr(item.title)
    }
    // A left click.
    function useTrayEntry(item) {
        if (item.app) tray.activate(item.key)
        else if (item.key === "builtin:updates") model.openUpdates()
        else if (item.key === "builtin:clipboard") model.openPanel("clipboard")
        else if (item.key === "builtin:volume") model.openPanel("audio")
        else if (item.key === "builtin:battery") model.openPanel("battery")
        else if (item.key === "builtin:bluetooth") model.openPanel("bluetooth")
        else if (item.key === "builtin:network") model.openPanel("networks")
        else if (item.key === "builtin:quick-settings") model.openPanel("quick")
    }
    // A right click on an icon in the taskbar.
    function trayEntryMenu(item, button, x, y) {
        if (item.app) {
            trayClicks[item.key] = { x: x, y: y }
            tray.openMenu(item.key)
        } else {
            menu.show(entryActions(item.key), button, x, y)
        }
    }
    function entryActions(key) {
        let actions = []
        switch (key) {
        case "builtin:updates": actions = [
            { text: "Open updates", icon: "software-update-available-symbolic", run: () => model.openUpdates() },
            { text: "Check for updates", icon: "view-refresh-symbolic", run: () => model.checkUpdates() }]; break
        case "builtin:clipboard": actions = [{ text: "Open Clipboard", icon: "edit-paste-symbolic", run: () => model.openPanel("clipboard") }]; break
        case "builtin:volume": actions = [
            { text: status.volume && status.volume[1] ? "Unmute" : "Mute", icon: "audio-volume-muted-symbolic", run: () => model.toggleMute() },
            { text: "Sound settings", icon: "emblem-system-symbolic", run: () => settings("sound") }]; break
        case "builtin:battery": actions = [
            { text: look.showBatteryPercent ? "Hide battery percentage" : "Show battery percentage", icon: "battery-good-symbolic", run: () => look.toggle("dock_battery_percent") },
            { text: "Battery settings", icon: "emblem-system-symbolic", run: () => settings("battery") }]; break
        case "builtin:bluetooth": actions = [
            { text: status.bluetooth ? "Turn Bluetooth off" : "Turn Bluetooth on", icon: "bluetooth-active-symbolic", run: () => model.toggleRadio("bluetooth", !status.bluetooth) },
            { text: "Bluetooth settings", icon: "emblem-system-symbolic", run: () => settings("bluetooth") }]; break
        case "builtin:network": actions = [
            { text: status.wifi ? "Turn Wi-Fi off" : "Turn Wi-Fi on", icon: "network-wireless-symbolic", run: () => model.toggleRadio("wifi", !status.wifi) },
            { text: "Network settings", icon: "emblem-system-symbolic", run: () => settings("network") }]; break
        case "builtin:quick-settings": actions = [
            { text: "Quick Settings", icon: "valkyrie-quick-settings-symbolic", run: () => model.openPanel("quick") },
            { text: "System Settings", icon: "emblem-system-symbolic", run: () => settings("quick") }]; break
        }
        return actions
    }

    // Where the buttons are, for the panels that open from them.
    function spot(item) {
        const at = item.mapToItem(null, 0, 0)
        return [Math.round(gap + at.x), Math.round(gap + bar.width - (at.x + item.width)), gap + bar.height]
    }
    function publish() {
        let spots = [["launcher", ...spot(launcher)], ["clock", ...spot(clock)], ["quick", ...spot(quickSettings)],
                     ["power", ...spot(quickSettings)]]
        model.publish(JSON.stringify(spots))
    }

    Timer {
        interval: 300; running: true; repeat: true
        onTriggered: { look.reload(); model.refresh() }
    }
    Timer { interval: 500; running: true; repeat: true; onTriggered: bar.publish() }

    function appMenu(app) {
        let entries = []
        const actions = app.actions || []
        if (app.installed && !(app.running && actions.some(a => a.id.toLowerCase() === "new-window")))
            entries.push({ text: app.running ? "New window" : "Open", icon: "window-new-symbolic", run: () => model.launch(app.id) })
        entries.push(...menu.appShortcuts(app.id, actions, null))
        if (app.running)
            entries.push(app.focused ? { text: "Minimize", icon: "window-minimize-symbolic", run: () => model.activate(app.running) }
                                     : { text: "Show", icon: "view-reveal-symbolic", run: () => model.activate(app.running) })
        entries.push({ separator: true })
        entries.push({ text: app.pinned ? "Unpin from taskbar" : "Pin to taskbar", icon: "view-pin-symbolic",
                       run: () => model.pin(app.id, !app.pinned) })
        if (app.installed)
            entries.push({ text: "Add to desktop", icon: "user-desktop-symbolic", run: () => model.addToDesktop(app.id) })
        if (app.running) {
            entries.push({ separator: true })
            entries.push({ text: "Close", icon: "window-close-symbolic", danger: true, run: () => model.close(app.running) })
        }
        return entries
    }

    // ---- Hover previews: small live pictures of an open app's windows, above its button.
    property var hoverWanted: null
    property Item hoverButton: null
    function hoverApp(app, button) {
        hoverWanted = app
        hoverButton = button
        previewLeave.stop()
        if (preview.opened && preview.app && preview.app.id === app.id)
            return
        if (preview.opened)
            showPreview()
        else
            previewShow.restart()
    }
    function leaveApp() {
        previewShow.stop()
        previewLeave.restart()
    }
    function showPreview() {
        if (!hoverWanted || !hoverButton)
            return
        preview.app = hoverWanted
        preview.button = hoverButton
        fillPreview()
        if (previewCards.count > 0)
            preview.visible = true
    }
    // Updates the cards in place, so the pictures change without the cards being made again.
    function fillPreview() {
        if (!preview.app)
            return
        const list = JSON.parse(model.previews(preview.app.running) || "[]")
        const same = list.length === previewCards.count && list.every((w, i) => previewCards.get(i).winId === w.id)
        if (!same) {
            previewCards.clear()
            for (const w of list)
                previewCards.append({ winId: w.id, title: w.title, thumb: w.thumb, minimized: w.minimized })
        } else {
            list.forEach((w, i) => {
                previewCards.setProperty(i, "title", w.title)
                if (w.thumb !== "")
                    previewCards.setProperty(i, "thumb", w.thumb)
                previewCards.setProperty(i, "minimized", w.minimized)
            })
        }
        if (list.length === 0)
            preview.shut()
    }
    Timer { id: previewShow; interval: 350; onTriggered: bar.showPreview() }
    Timer {
        id: previewLeave
        interval: 300
        onTriggered: if (!previewHover.hovered) preview.shut()
    }
    // A first fill shows the windows with their pictures as soon as Odin has drawn them.
    Timer { interval: 500; repeat: true; running: preview.opened; onTriggered: bar.fillPreview() }
    ListModel { id: previewCards }

    // A small layer-shell window of its own above the button, rather than a Popup: a popup
    // window wants a grab, which a compositor may refuse on hover alone (nothing was clicked).
    Window {
        id: preview
        property var app: null
        property Item button: null
        readonly property bool opened: visible
        function shut() { visible = false }
        visible: false
        color: "transparent"
        title: "Taskbar preview"
        width: previewFrame.implicitWidth
        height: previewFrame.implicitHeight
        onVisibleChanged: if (!visible) {
            app = null
            previewCards.clear()
            model.clearPreviews()
            if (look.dockAutoHide && !barHover.hovered)
                hideTimer.restart()
        }

        LayerShell.Window.scope: "valkyrie-dock-preview"
        LayerShell.Window.layer: LayerShell.Window.LayerTop
        LayerShell.Window.anchors: LayerShell.Window.AnchorBottom | LayerShell.Window.AnchorLeft
        LayerShell.Window.exclusionZone: -1
        LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone
        LayerShell.Window.margins.bottom: bar.gap + bar.height + 8
        LayerShell.Window.margins.left: {
            if (!button)
                return bar.gap
            const at = button.mapToItem(null, 0, 0)
            const centred = Math.round(bar.gap + at.x + button.width / 2 - width / 2)
            return Math.max(bar.gap, Math.min(centred, Screen.width - width - bar.gap))
        }

        Rectangle {
            id: previewFrame
            anchors.fill: parent
            implicitWidth: previewRow.implicitWidth + 16
            implicitHeight: previewRow.implicitHeight + 16
            radius: 16
            color: look.alpha(look.bg, 0.96)
            border.width: look.contrast ? 2 : 1
            border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
            // On the frame, which holds the cards, so being over a card counts as being here.
            HoverHandler {
                id: previewHover
                onHoveredChanged: hovered ? previewLeave.stop() : previewLeave.restart()
            }
        Row {
            id: previewRow
            anchors.centerIn: parent
            spacing: 8
            Repeater {
                model: previewCards
                delegate: Rectangle {
                    id: card
                    required property int winId
                    required property string title
                    required property string thumb
                    required property bool minimized
                    width: 212
                    height: 166
                    radius: 12
                    color: cardArea.containsMouse ? look.alpha(look.accent, 0.18) : look.alpha(look.raised, 0.6)
                    border.width: cardArea.containsMouse ? 1 : 0
                    border.color: look.alpha(look.accent, 0.6)
                    // Clicking anywhere on the card brings the window forward.
                    MouseArea {
                        id: cardArea
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
                        cursorShape: Qt.PointingHandCursor
                        onClicked: (event) => {
                            if (event.button === Qt.MiddleButton)
                                model.closeWindow(card.winId)
                            else
                                model.focusWindow(card.winId)
                            preview.shut()
                        }
                    }
                    RowLayout {
                        id: cardHead
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 8
                        spacing: 6
                        Text {
                            Layout.fillWidth: true
                            text: card.title || (preview.app ? preview.app.name : "")
                            color: look.text
                            elide: Text.ElideRight
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                            font.weight: Font.DemiBold
                        }
                        Rectangle {
                            Layout.preferredWidth: 22
                            Layout.preferredHeight: 22
                            radius: 11
                            visible: cardArea.containsMouse || closeArea.containsMouse
                            color: closeArea.containsMouse ? "#BF616A" : look.alpha(look.raised, 0.9)
                            IconImage {
                                anchors.centerIn: parent
                                name: "window-close-symbolic"
                                width: 12; height: 12
                                sourceSize: Qt.size(12, 12)
                                color: look.text
                            }
                            MouseArea {
                                id: closeArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: model.closeWindow(card.winId)
                            }
                            Accessible.role: Accessible.Button
                            Accessible.name: bar.tr("Close")
                        }
                    }
                    Item {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: cardHead.bottom
                        anchors.bottom: parent.bottom
                        anchors.margins: 8
                        anchors.topMargin: 6
                        Image {
                            id: picture
                            anchors.fill: parent
                            source: card.thumb
                            fillMode: Image.PreserveAspectFit
                            smooth: true
                            mipmap: true
                            opacity: card.minimized ? 0.55 : 1
                        }
                        // Until Odin has drawn it (or for a window that never drew): its icon.
                        IconImage {
                            anchors.centerIn: parent
                            visible: picture.status !== Image.Ready
                            name: preview.app && !preview.app.icon.startsWith("/") ? preview.app.icon : ""
                            source: preview.app && preview.app.icon.startsWith("/") ? "file://" + preview.app.icon : ""
                            width: 48; height: 48
                            sourceSize: Qt.size(48, 48)
                        }
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: card.title
                }
            }
        }
        }
    }

    Rectangle {
        id: dock
        x: 0
        y: bar.height - bar.expandedHeight
        width: parent.width
        height: bar.expandedHeight
        radius: 22
        color: look.contrast ? look.bg : look.alpha(look.bg, look.taskbarOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)

        // Anywhere on the taskbar that is not a button.
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.RightButton
            onClicked: (event) => menu.show([
                { text: "Taskbar settings", icon: "emblem-system-symbolic", run: () => bar.settings("dock") },
                { text: "Change wallpaper", icon: "preferences-desktop-wallpaper-symbolic", run: () => bar.settings("wallpaper") },
            ], dock, event.x, event.y)
        }

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            spacing: 4

            // Left: the launcher and the apps.
            BarButton {
                id: launcher
                shell: look
                iconName: "view-app-grid-symbolic"
                tip: bar.tr("All apps (Super+Space)")
                onClicked: model.openPanel("apps")
                onRightClicked: (x, y) => menu.show([
                    { text: "All apps", icon: "view-app-grid-symbolic", run: () => model.openPanel("apps") },
                    { text: "Terminal", icon: "utilities-terminal-symbolic", run: () => look.run("valkyrie-terminal", "") },
                    { text: "Files", icon: "folder-symbolic", run: () => look.run("valkyrie-files", "") },
                    { text: "Settings", icon: "emblem-system-symbolic", run: () => look.run("valkyrie-settings", "") },
                ], launcher, x, y)
            }
            BarSeparator { shell: look }
            Repeater {
                model: bar.apps
                delegate: BarButton {
                    id: appButton
                    required property var modelData
                    shell: look
                    symbolic: false
                    iconSize: look.iconSize
                    implicitWidth: iconSize + 12
                    implicitHeight: iconSize + 14
                    iconName: modelData.icon.startsWith("/") ? "" : modelData.icon
                    iconSource: modelData.icon.startsWith("/") ? "file://" + modelData.icon : ""
                    iconItem.anchors.verticalCenterOffset: -3
                    // Open apps show their windows on hover instead of a tooltip.
                    tip: modelData.running ? "" : modelData.name
                    onHoveredChanged: hovered && modelData.running ? bar.hoverApp(modelData, appButton) : bar.leaveApp()
                    onClicked: {
                        preview.shut()
                        modelData.running ? bar.taskbarModel.activate(modelData.running) : bar.taskbarModel.launch(modelData.id)
                    }
                    onMiddleClicked: {
                        preview.shut()
                        bar.taskbarModel.launch(modelData.id)
                    }
                    onRightClicked: (x, y) => { preview.shut(); menu.show(bar.appMenu(modelData), appButton, x, y) }
                    // Running: a dot; focused: a wider dot in the accent colour.
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 2
                        height: 5
                        radius: 3
                        width: appButton.modelData.focused ? 14 : 5
                        visible: appButton.modelData.running !== ""
                        color: appButton.modelData.focused ? look.accent : look.alpha(look.dim, 0.9)
                        Behavior on width { NumberAnimation { duration: 150 } }
                    }
                }
            }

            Item { Layout.fillWidth: true }

            // Right: recording, the ordered app/system tray, the clock, then Quick Settings.
            Rectangle {
                visible: model.recording !== ""
                implicitWidth: recordingText.implicitWidth + 20
                implicitHeight: 28
                radius: 12
                color: recordingMouse.containsMouse ? "#d0707a" : "#BF616A"
                Text {
                    id: recordingText
                    anchors.centerIn: parent
                    text: model.recording
                    color: "#ECEFF4"
                    font.pixelSize: Math.round(12 * look.textScale)
                    font.bold: true
                    font.family: "Inter"
                }
                MouseArea {
                    id: recordingMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: model.stopRecording()
                }
            }
            Row {
                id: trayRow
                spacing: 1
                Repeater {
                    model: bar.shownTrayKeys === "" ? [] : bar.shownTrayKeys.split("\n")
                    // One icon in the taskbar, for a program or for the system. It finds its entry by key, so a
                    // new volume or battery level changes the icon without the button being made again.
                    delegate: BarButton {
                        id: trayButton
                        required property string modelData
                        readonly property var entry: bar.trayEntry(modelData)
                        readonly property bool updates: modelData === "builtin:updates"
                        readonly property bool percent: modelData === "builtin:battery" && look.showBatteryPercent && !!bar.status.battery
                        shell: look
                        compact: true
                        implicitWidth: percent ? 32 + Math.ceil(percentText.implicitWidth) + 2 : 32
                        tip: bar.entryTip(entry)
                        onClicked: {
                            delete bar.trayClicks[modelData]
                            bar.useTrayEntry(entry)
                        }
                        onRightClicked: (x, y) => bar.trayEntryMenu(entry, trayButton, x, y)
                        Component.onCompleted: bar.trayButtons[modelData] = trayButton
                        Component.onDestruction: if (bar.trayButtons[modelData] === trayButton) delete bar.trayButtons[modelData]

                        TrayIcon {
                            x: Math.round((32 - width) / 2)
                            anchors.verticalCenter: parent.verticalCenter
                            size: trayButton.updates ? 20 : 18
                            shell: look
                            name: bar.entryIcon(trayButton.entry)
                            source: bar.entrySource(trayButton.entry)
                            fallback: trayButton.entry.fallback || ""
                        }
                        Text {
                            id: percentText
                            x: 27
                            anchors.verticalCenter: parent.verticalCenter
                            visible: trayButton.percent
                            text: bar.status.battery ? bar.status.battery[0] + "%" : ""
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * look.textScale)
                            font.weight: Font.Medium
                        }
                        Rectangle {
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            anchors.rightMargin: 3
                            anchors.bottomMargin: 5
                            visible: trayButton.updates
                            width: 12
                            height: 12
                            radius: 6
                            color: model.updateCount > 0 ? "#BF616A" : "#A3BE8C"
                            border.width: 1
                            border.color: look.bg
                            Text {
                                anchors.centerIn: parent
                                text: model.updateCount > 0 ? "↓" : "✓"
                                color: model.updateCount > 0 ? "#ECEFF4" : "#2E3440"
                                font.pixelSize: 8
                                font.bold: true
                            }
                        }
                    }
                }
            }
            BarButton {
                id: trayOverflow
                shell: look
                compact: true
                iconName: trayPanel.active ? "pan-down-symbolic" : "pan-up-symbolic"
                tip: bar.tr("Show hidden icons")
                active: trayPanel.active
                visible: bar.overflowTrayKeys !== ""
                onClicked: trayPanel.toggle()
                onRightClicked: (x, y) => bar.settings("tray")
            }
            BarSeparator { shell: look }

            // The clock, which also opens the calendar and notifications. A small light in its
            // corner says there is something to read: filled when there is, a ring in Do not disturb.
            Item {
                id: clock
                implicitWidth: Math.max(dateText.implicitWidth, timeText.implicitWidth) + 12
                implicitHeight: 38
                property date now: new Date()
                Timer { interval: 1000; running: true; repeat: true; onTriggered: clock.now = new Date() }
                Rectangle {
                    anchors.fill: parent
                    radius: 12
                    color: clockMouse.containsMouse ? look.alpha(look.accent, 0.16) : "transparent"
                }
                Column {
                    anchors.centerIn: parent
                    Text {
                        id: dateText
                        anchors.horizontalCenter: parent.horizontalCenter
                        visible: look.showDate
                        text: Qt.formatDate(clock.now, "ddd, MMM d")
                        color: look.dim
                        font.pixelSize: Math.round(10 * look.textScale)
                        font.family: "Inter"
                    }
                    Text {
                        id: timeText
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: Qt.formatTime(clock.now, look.clock24H
                            ? (look.clockSeconds ? "HH:mm:ss" : "HH:mm")
                            : (look.clockSeconds ? "h:mm:ss AP" : "h:mm AP"))
                        color: look.text
                        font.pixelSize: Math.round(13 * look.textScale)
                        font.weight: Font.DemiBold
                        font.family: "Inter"
                    }
                }
                Rectangle {
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.topMargin: 1
                    visible: model.unread > 0 || look.doNotDisturb
                    width: model.unread > 0 ? 8 : 6
                    height: width
                    radius: width / 2
                    color: model.unread > 0 ? look.accent : "transparent"
                    border.width: model.unread > 0 ? 0 : 1.5
                    border.color: look.alpha(look.dim, 0.9)
                }
                MouseArea {
                    id: clockMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onClicked: (event) => {
                        if (event.button !== Qt.RightButton)
                            return model.notifications("Toggle")
                        const quiet = look.doNotDisturb
                        menu.show([
                            { text: "Open calendar and notifications", icon: "valkyrie-bell-symbolic", run: () => model.notifications("Toggle") },
                            { text: quiet ? "Turn off Do not disturb" : "Do not disturb", icon: "valkyrie-bell-off-symbolic",
                              run: () => look.toggle("do_not_disturb") },
                            { text: look.quietMinutes > 0 ? bar.tr("Cancel timer") + " · " + look.quietMinutes + " " + bar.tr("min left")
                                                          : bar.tr("Do not disturb for 1 hour"),
                              icon: "preferences-system-time-symbolic", run: () => look.quietFor(look.quietMinutes > 0 ? 0 : 60) },
                            { text: "Clear all notifications", icon: "edit-clear-all-symbolic", run: () => model.notifications("Clear") },
                            { separator: true },
                            { text: "Copy today's date", icon: "edit-copy-symbolic",
                              run: () => model.copy(Qt.formatDate(new Date(), "dddd, d MMMM yyyy")) },
                            { text: look.clock24H ? "Use 12-hour clock" : "Use 24-hour clock", icon: "preferences-system-time-symbolic",
                              run: () => look.toggle("clock_24h") },
                            { text: look.clockSeconds ? "Hide seconds" : "Show seconds", icon: "preferences-system-time-symbolic",
                              run: () => look.toggle("clock_seconds") },
                            { text: "Date & time settings", icon: "emblem-system-symbolic", run: () => bar.settings("datetime") },
                            { text: "Notification settings", icon: "emblem-system-symbolic", run: () => bar.settings("notifications") },
                        ], clock, event.x, event.y)
                    }
                }
                ToolTip {
                    id: clockTip
                    popupType: Popup.Window
                    visible: clockMouse.containsMouse
                    delay: 600
                    text: model.unread === 0 ? (look.doNotDisturb ? bar.tr("Calendar and notifications (Do not disturb is on)")
                                                                   : bar.tr("Calendar and notifications"))
                        : model.unread === 1 ? bar.tr("1 new notification") : model.unread + " " + bar.tr("new notifications")
                    contentItem: Text { text: clockTip.text; color: look.text; font.family: "Inter"; font.pixelSize: Math.round(12 * look.textScale) }
                    background: Rectangle { color: look.panel; radius: 8; border.color: look.alpha(look.accent, 0.35) }
                }
            }
            // Quick Settings sits on the far side of the clock; power actions stay in the app menu.
            BarButton {
                id: quickSettings
                shell: look
                compact: true
                visible: bar.systemIconVisible("quick-settings", true)
                iconName: "valkyrie-quick-settings-symbolic"
                tip: bar.tr("Quick Settings")
                onClicked: model.openPanel("quick")
                onRightClicked: (x, y) => menu.show(bar.entryActions("builtin:quick-settings"), quickSettings, x, y)
            }
        }
    }

    Connections {
        target: look
        function onDockAutoHideChanged() {
            hideTimer.stop()
            bar.autoHideNow = look.dockAutoHide && !barHover.hovered
        }
    }
}
