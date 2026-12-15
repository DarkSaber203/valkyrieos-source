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
    property var apps: JSON.parse(model.apps || "[]")
    property var status: JSON.parse(model.status || "{}")
    property var allTrayItems: JSON.parse(tray.items || "[]")
    property var trayModes: JSON.parse(look.trayVisibility || "{}")
    property var trayItems: allTrayItems.filter(item => trayEntryVisible(item))
    property var hiddenTrayItems: allTrayItems.filter(item => trayEntryInOverflow(item))
    property var trayButtons: ({})
    property var trayClicks: ({})

    color: "transparent"
    title: "Taskbar"
    width: Screen.width - 2 * gap
    height: Math.max(56, look.iconSize + 24)
    visible: true

    LayerShell.Window.scope: "valkyrie-dock"
    LayerShell.Window.layer: LayerShell.Window.LayerTop
    LayerShell.Window.anchors: LayerShell.Window.AnchorBottom | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.margins.left: gap
    LayerShell.Window.margins.right: gap
    LayerShell.Window.margins.bottom: gap
    LayerShell.Window.exclusionZone: height
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    Shell { id: look }
    TaskbarModel { id: model }
    Tray {
        id: tray
        onMenuReady: (key, json) => {
            // An icon kept in the arrow menu has no button of its own.
            const button = bar.trayButtons[key] || trayOverflow
            if (!button)
                return
            const entries = JSON.parse(json).map(line => line.separator ? { separator: true } : {
                text: "    ".repeat(line.depth) + line.label,
                enabled: line.enabled && !line.heading,
                run: () => tray.choose(key, line.id),
            })
            const pt = bar.trayClicks[key]
            menu.show(entries, button, pt ? pt[0] : button.width / 2, pt ? pt[1] : 0)
        }
    }
    ValkyrieMenu { id: menu; shell: look }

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
    function hiddenBuiltinTrayItems() {
        const entries = [
            { key: "builtin:quick-settings", title: "Quick Settings", icon: "valkyrie-quick-settings-symbolic", panel: "quick" },
            { key: "builtin:clipboard", title: "Clipboard", icon: "edit-paste-symbolic", panel: "clipboard" },
            { key: "builtin:volume", title: "Volume", icon: "audio-volume-high-symbolic", panel: "audio" },
            { key: "builtin:battery", title: "Battery", icon: "battery-good-symbolic", panel: "battery" },
            { key: "builtin:bluetooth", title: "Bluetooth", icon: "bluetooth-active-symbolic", panel: "bluetooth" },
            { key: "builtin:network", title: "Network", icon: "network-wireless-symbolic", panel: "networks" },
            { key: "builtin:updates", title: "System updates", icon: "software-update-available-symbolic", panel: "updates" },
        ]
        return entries.filter(item => trayMode(item.key) === "hidden")
    }

    // Where the buttons are, for the panels that open from them.
    function spot(item) {
        const at = item.mapToItem(null, 0, 0)
        return [Math.round(gap + at.x), Math.round(gap + bar.width - (at.x + item.width)), gap + bar.height]
    }
    function publish() {
        let spots = [["launcher", ...spot(launcher)], ["clock", ...spot(clock)], ["power", ...spot(power)]]
        const shown = [quickSettings, volume, battery, bluetooth, wifi].filter(b => b.visible)
        if (shown.length) {
            const first = spot(shown[0]), last = spot(shown[shown.length - 1])
            spots.push(["quick", first[0], last[1], first[2]])
        } else {
            spots.push(["quick", ...spot(trayRow)])
        }
        model.publish(JSON.stringify(spots))
    }

    Timer {
        interval: 300; running: true; repeat: true
        onTriggered: { look.reload(); model.refresh() }
    }
    Timer { interval: 500; running: true; repeat: true; onTriggered: bar.publish() }

    function appMenu(app) {
        let entries = []
        if (app.installed)
            entries.push({ text: app.running ? "New window" : "Open", icon: "window-new-symbolic", run: () => model.launch(app.id) })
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
        anchors.fill: parent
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
                        modelData.running ? model.activate(modelData.running) : model.launch(modelData.id)
                    }
                    onMiddleClicked: {
                        preview.shut()
                        model.launch(modelData.id)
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

            // Right: recording, the programs' icons, the system icons, the clock, power.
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
                spacing: 2
                Repeater {
                    model: bar.trayItems
                    delegate: BarButton {
                        id: trayButton
                        required property var modelData
                        shell: look
                        symbolic: false
                        iconName: modelData.iconName
                        iconSource: modelData.iconSource
                        tip: modelData.title
                        onClicked: tray.activate(modelData.key)
                        onRightClicked: (x, y) => { bar.trayClicks[modelData.key] = [x, y]; tray.openMenu(modelData.key) }
                        Component.onCompleted: bar.trayButtons[modelData.key] = trayButton
                        Component.onDestruction: if (bar.trayButtons[modelData.key] === trayButton) { delete bar.trayButtons[modelData.key]; delete bar.trayClicks[modelData.key] }
                    }
                }
            }
            BarButton {
                id: trayOverflow
                shell: look
                iconName: "pan-up-symbolic"
                tip: bar.tr("Hidden tray icons")
                visible: bar.hiddenTrayItems.length > 0 || bar.hiddenBuiltinTrayItems().length > 0
                onClicked: {
                    const builtins = bar.hiddenBuiltinTrayItems().map(item => ({
                        text: item.title,
                        icon: item.icon,
                        run: () => item.panel === "updates" ? model.openUpdates() : model.openPanel(item.panel),
                    }))
                    const apps = bar.hiddenTrayItems.map(item => ({
                        text: item.title || item.key,
                        icon: item.iconName || "application-x-executable",
                        iconSource: item.iconSource || "",
                        run: () => tray.activate(item.key),
                    }))
                    const entries = builtins.concat(apps)
                    menu.show(entries, trayOverflow, 0, 0)
                }
                onRightClicked: (x, y) => bar.settings("tray")
            }
            // Updates icon: ValkyrieOS logo with a green check mark when up to date,
            // or a red download arrow when updates are waiting.
            BarButton {
                id: updatesButton
                shell: look
                visible: bar.systemIconVisible("updates", true)
                symbolic: false
                iconSize: 20
                iconSource: "file:///usr/share/icons/hicolor/scalable/apps/valkyrieos-logo.svg"
                tip: model.checkingUpdates ? bar.tr("Checking for updates…")
                    : model.updateCount > 0
                        ? (model.updateCount === 1
                            ? bar.tr("1 update available")
                            : model.updateCount + " " + bar.tr("updates available"))
                        : bar.tr("System is up to date")
                onClicked: model.openUpdates()
                onRightClicked: (x, y) => menu.show([
                    { text: "Open updates", icon: "software-update-available-symbolic", run: () => model.openUpdates() },
                    { text: "Check for updates", icon: "view-refresh-symbolic", run: () => model.checkUpdates() },
                ], updatesButton, x, y)

                Rectangle {
                    id: updateBadge
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    anchors.rightMargin: 4
                    anchors.bottomMargin: 4
                    width: 14
                    height: 14
                    radius: 7
                    color: model.updateCount > 0 ? "#BF616A" : "#A3BE8C"
                    border.width: 1.5
                    border.color: look.bg

                    Canvas {
                        id: updateBadgeGlyph
                        anchors.fill: parent
                        property bool pending: model.updateCount > 0
                        onPendingChanged: requestPaint()
                        onPaint: {
                            const ctx = getContext("2d")
                            ctx.reset()
                            ctx.clearRect(0, 0, width, height)
                            ctx.lineCap = "round"
                            ctx.lineJoin = "round"
                            ctx.lineWidth = 1.8
                            if (pending) {
                                // Downward arrow for waiting updates.
                                ctx.strokeStyle = "#ECEFF4"
                                ctx.beginPath()
                                ctx.moveTo(7, 3.6)
                                ctx.lineTo(7, 9.8)
                                ctx.moveTo(4.4, 7.6)
                                ctx.lineTo(7, 10.2)
                                ctx.lineTo(9.6, 7.6)
                                ctx.stroke()
                            } else {
                                // Check mark when everything is up to date.
                                ctx.strokeStyle = "#0D0F14"
                                ctx.beginPath()
                                ctx.moveTo(4.1, 7.2)
                                ctx.lineTo(6.2, 9.3)
                                ctx.lineTo(10.1, 4.9)
                                ctx.stroke()
                            }
                        }
                    }
                }
            }
            // Quick Settings has its own sliders button; Bluetooth and Wi-Fi open their dedicated drawers.
            BarButton {
                id: clipboardBtn
                shell: look
                visible: bar.systemIconVisible("clipboard", look.showClipboard)
                iconName: "edit-paste-symbolic"
                tip: bar.tr("Clipboard")
                onClicked: model.openPanel("clipboard")
                onRightClicked: (x, y) => menu.show([
                    { text: "Hide clipboard icon", icon: "edit-paste-symbolic",
                      run: () => look.toggle("dock_clipboard") },
                ], clipboardBtn, x, y)
            }
            BarButton {
                id: quickSettings
                shell: look
                visible: bar.systemIconVisible("quick-settings", true)
                iconName: "valkyrie-quick-settings-symbolic"
                tip: bar.tr("Quick Settings")
                onClicked: model.openPanel("quick")
                onRightClicked: (x, y) => menu.show([
                    { text: "Quick Settings", icon: "valkyrie-quick-settings-symbolic", run: () => model.openPanel("quick") },
                    { text: "System Settings", icon: "emblem-system-symbolic", run: () => bar.settings("quick") },
                ], quickSettings, x, y)
            }
            BarButton {
                id: volume
                shell: look
                readonly property var level: bar.status.volume
                visible: bar.systemIconVisible("volume", !!level)
                iconName: !level ? "audio-volume-high-symbolic" : level[1] ? "audio-volume-muted-symbolic"
                    : level[0] <= 33 ? "audio-volume-low-symbolic"
                    : level[0] <= 66 ? "audio-volume-medium-symbolic" : "audio-volume-high-symbolic"
                tip: level ? bar.tr("Volume") + " " + level[0] + "%" : ""
                onClicked: model.openPanel("audio")
                onRightClicked: (x, y) => menu.show([
                    { text: level && level[1] ? "Unmute" : "Mute", icon: "audio-volume-muted-symbolic",
                      run: () => model.toggleMute() },
                    { text: "Sound settings", icon: "emblem-system-symbolic", run: () => bar.settings("sound") },
                ], volume, x, y)
            }
            Item {
                id: battery
                readonly property var level: bar.status.battery
                // Plugged in and full (or held at its charge limit): green.
                readonly property bool topped: !!level && !!level[2] && !level[1] && level[0] >= 80
                readonly property string iconName: !level ? "battery-good-symbolic" : level[1] ? "battery-good-charging-symbolic"
                    : level[0] <= 15 ? "battery-caution-symbolic"
                    : level[0] <= 40 ? "battery-low-symbolic"
                    : level[0] <= 80 ? "battery-good-symbolic" : "battery-full-symbolic"
                visible: bar.systemIconVisible("battery", !!level)
                implicitWidth: look.showBatteryPercent ? (batteryRow.implicitWidth + 14) : 34
                implicitHeight: 34

                Rectangle {
                    anchors.fill: parent
                    radius: 10
                    color: batteryArea.containsMouse ? look.alpha(look.accent, 0.16) : "transparent"
                    scale: batteryArea.pressed ? 0.94 : 1
                    Behavior on scale { NumberAnimation { duration: 100 } }
                }
                Row {
                    id: batteryRow
                    anchors.centerIn: parent
                    spacing: 5
                    IconImage {
                        anchors.verticalCenter: parent.verticalCenter
                        name: battery.iconName
                        width: 18; height: 18
                        sourceSize: Qt.size(18, 18)
                        color: battery.topped ? look.positive : look.text
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: look.showBatteryPercent && !!battery.level
                        text: battery.level ? (battery.level[0] + "%") : ""
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * look.textScale)
                        font.weight: Font.Medium
                    }
                }
                ToolTip.visible: batteryArea.containsMouse
                ToolTip.delay: 450
                ToolTip.text: battery.level ? bar.tr("Battery") + " " + battery.level[0] + "%"
                    + (battery.topped ? " · " + bar.tr("Plugged in") : "") : ""
                MouseArea {
                    id: batteryArea
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    cursorShape: Qt.PointingHandCursor
                    onClicked: (e) => {
                        if (e.button === Qt.RightButton) {
                            menu.show([
                                { text: look.showBatteryPercent ? "Hide battery percentage" : "Show battery percentage",
                                  icon: "battery-good-symbolic",
                                  run: () => look.toggle("dock_battery_percent") },
                                { text: "Battery settings", icon: "emblem-system-symbolic", run: () => bar.settings("battery") },
                            ], battery, e.x, e.y)
                        } else {
                            model.openPanel("battery")
                        }
                    }
                }
            }
            BarButton {
                id: bluetooth
                shell: look
                readonly property var on: bar.status.bluetooth
                visible: bar.systemIconVisible("bluetooth", on === true || on === false)
                iconName: on ? "bluetooth-active-symbolic" : "bluetooth-disabled-symbolic"
                tip: bar.tr(on ? "Bluetooth on" : "Bluetooth off")
                // Opens `valkyrie-quick --bluetooth`, the device list and adapter controls only.
                onClicked: model.openPanel("bluetooth")
                onRightClicked: (x, y) => menu.show([
                    { text: on ? "Turn Bluetooth off" : "Turn Bluetooth on", icon: "bluetooth-active-symbolic",
                      run: () => { model.toggleRadio("bluetooth", !on) } },
                    { text: "Bluetooth settings", icon: "emblem-system-symbolic", run: () => bar.settings("bluetooth") },
                ], bluetooth, x, y)
            }
            BarButton {
                id: wifi
                shell: look
                readonly property var on: bar.status.wifi
                // The connection in use: a cable, Wi-Fi (with its signal), or none; and whether it
                // reaches the internet.
                readonly property var link: bar.status.network || ({ kind: "", name: "", signal: 0, connecting: false, internet: "" })
                readonly property bool noInternet: link.internet === "limited" || link.internet === "offline"
                readonly property bool signIn: link.internet === "portal"
                visible: bar.systemIconVisible("network", on === true || on === false || link.kind !== "" || bar.status.network !== undefined)
                iconName: {
                    if (link.kind === "wired")
                        return link.connecting ? "network-wired-acquiring-symbolic"
                            : noInternet || signIn ? "network-wired-no-route-symbolic" : "network-wired-symbolic"
                    if (link.kind === "wifi") {
                        if (link.connecting)
                            return "network-wireless-acquiring-symbolic"
                        if (noInternet || signIn)
                            return "network-wireless-no-route-symbolic"
                        const s = link.signal
                        return s >= 80 ? "network-wireless-signal-excellent-symbolic"
                            : s >= 55 ? "network-wireless-signal-good-symbolic"
                            : s >= 30 ? "network-wireless-signal-ok-symbolic"
                            : s >= 5 ? "network-wireless-signal-weak-symbolic" : "network-wireless-signal-none-symbolic"
                    }
                    if (on === false)
                        return "network-wireless-disabled-symbolic"
                    return on === true ? "network-wireless-offline-symbolic" : "network-offline-symbolic"
                }
                tip: {
                    const where = link.kind === "wired" ? bar.tr("Ethernet") : link.name
                    if (link.kind !== "") {
                        const how = link.connecting ? bar.tr("Connecting…")
                            : signIn ? bar.tr("Sign in needed")
                            : noInternet ? bar.tr("No internet")
                            : link.kind === "wifi" ? link.signal + "%" : bar.tr("Connected")
                        return where + " · " + how
                    }
                    return bar.tr(on === false ? "Wi-Fi off" : "Not connected")
                }
                onClicked: model.openPanel("networks")
                onRightClicked: (x, y) => menu.show((on === true || on === false ? [
                    { text: on ? "Turn Wi-Fi off" : "Turn Wi-Fi on", icon: "network-wireless-symbolic",
                      run: () => { model.toggleRadio("wifi", !on) } },
                ] : []).concat([
                    { text: "Network settings", icon: "emblem-system-symbolic", run: () => bar.settings("network") },
                ]), wifi, x, y)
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
            BarButton {
                id: power
                shell: look
                iconName: "system-shutdown-symbolic"
                tip: bar.tr("Power (Super+Escape)")
                onClicked: model.openPanel("power")
                onRightClicked: (x, y) => menu.show([
                    { text: "Lock screen", icon: "system-lock-screen-symbolic", run: () => model.lock() },
                    { text: "Power menu", icon: "system-shutdown-symbolic", run: () => model.openPanel("power") },
                ], power, x, y)
            }
        }
    }
}
