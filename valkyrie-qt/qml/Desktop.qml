import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import org.kde.layershell as LayerShell
import Valkyrie

// The desktop: Trash and ~/Desktop icons on the bottom layer, above the wallpaper and below
// every window. Click folders for a glance card; drag icons to move, into folders, or to Trash.
Window {
    id: win
    visible: true
    color: "transparent"

    LayerShell.Window.scope: "valkyrie-desktop"
    // The desktop lives below every window. While one of its dialogs is open (rename, new
    // folder, properties...) it rises to the top layer and takes the keyboard, so the dialog is
    // in front of windows and can be typed into at once; it goes back down when the dialog closes.
    readonly property bool asking: promptPopup.visible || addAppPopup.visible || propsPopup.visible
                                   || confirmPopup.visible || errDialog.visible || !!glance.visible
    LayerShell.Window.layer: asking ? LayerShell.Window.LayerTop : LayerShell.Window.LayerBottom
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: 0
    LayerShell.Window.keyboardInteractivity: asking ? LayerShell.Window.KeyboardInteractivityExclusive
                                                    : LayerShell.Window.KeyboardInteractivityOnDemand

    Shell { id: look }
    DesktopModel {
        id: desk
        onErrorTextChanged: {
            if (errorText !== "") {
                errDialog.text = errorText
                errDialog.open()
            }
        }
    }

    readonly property var icons: JSON.parse(desk.iconsJson || "[]")
    readonly property var glance: JSON.parse(desk.glanceJson || "{}")
    readonly property var apps: JSON.parse(desk.appsJson || "[]")
    readonly property var props: JSON.parse(desk.propsJson || "{}")

    function tr(t) { return look.tr(t) }

    onWidthChanged: if (width > 0 && height > 0) desk.setSize(width, height)
    onHeightChanged: if (width > 0 && height > 0) desk.setSize(width, height)

    Timer { interval: 2000; running: true; repeat: true; onTriggered: look.reload() }

    TextEdit { id: clipBuf; visible: false }
    function copyText(text) {
        clipBuf.text = text
        clipBuf.selectAll()
        clipBuf.copy()
    }

    ValkyrieMenu { id: contextMenu; shell: look }

    function openBackgroundMenu(x, y) {
        desk.closeGlance()
        const entries = [
            { text: "Add app to desktop…", icon: "list-add-symbolic", run: () => {
                desk.loadApps()
                appSearch.text = ""
                addedApps = ({})
                addAppPopup.open()
                appSearch.forceActiveFocus()
            } },
            { text: "New folder…", icon: "folder-new-symbolic", run: () =>
                promptPopup.show(tr("New folder"), tr("New folder"), tr("Create"),
                    val => desk.bgAction("new_folder", val)) },
            { text: "New text file…", icon: "document-new-symbolic", run: () =>
                promptPopup.show(tr("New text file"), tr("New file.txt"), tr("Create"),
                    val => desk.bgAction("new_file", val)) },
        ]
        if (desk.canPaste) {
            entries.push({ text: "Paste", icon: "edit-paste-symbolic", run: () => desk.bgAction("paste", "") })
        }
        entries.push(
            { separator: true },
            { text: "Tidy up icons", icon: "view-sort-ascending-symbolic", run: () => desk.bgAction("tidy", "") },
            { text: "Open Desktop folder", icon: "folder-open-symbolic", run: () => desk.bgAction("open_folder", "") },
            { text: "Open terminal", icon: "utilities-terminal-symbolic", run: () => desk.bgAction("terminal", "") },
            { separator: true }
        )
        const wallpaper = desk.wallpaperState()
        const paused = wallpaper.endsWith("-paused")
        if (wallpaper.startsWith("slides")) {
            entries.push(
                { text: "Previous wallpaper", icon: "media-skip-backward-symbolic", run: () => desk.bgAction("wallpaper-previous", "") },
                { text: "Next wallpaper", icon: "media-skip-forward-symbolic", run: () => desk.bgAction("wallpaper-next", "") },
                { text: paused ? "Resume slideshow" : "Pause slideshow",
                  icon: paused ? "media-playback-start-symbolic" : "media-playback-pause-symbolic",
                  run: () => desk.bgAction("wallpaper-pause", "") }
            )
        } else if (wallpaper.startsWith("live")) {
            entries.push({
                text: paused ? "Resume live wallpapers" : "Pause live wallpapers",
                icon: paused ? "media-playback-start-symbolic" : "media-playback-pause-symbolic",
                run: () => desk.bgAction("wallpaper-pause", "")
            })
            if (!paused)
                entries.push({ text: "Restart wallpaper", icon: "view-refresh-symbolic", run: () => desk.bgAction("wallpaper-retry", "") })
        }
        entries.push(
            { text: "Configure Desktop and Wallpaper…", icon: "preferences-desktop-wallpaper-symbolic", run: () => desk.bgAction("wallpaper", "") },
            { text: "Display settings", icon: "video-display-symbolic", run: () => desk.bgAction("display", "") },
            { text: "Settings", icon: "emblem-system-symbolic", run: () => desk.bgAction("settings", "") }
        )
        contextMenu.show(entries, canvas, x, y)
    }

    function openTrashMenu(item, x, y) {
        desk.closeGlance()
        const entries = [
            { text: "Open", icon: "folder-open-symbolic", run: () => desk.trashAction("open") }
        ]
        if (!desk.trashEmpty) {
            entries.push({
                text: "Empty Trash",
                icon: "user-trash-symbolic",
                danger: true,
                run: () => confirmPopup.show(
                    tr("Empty Trash"),
                    tr("Delete everything in the Trash for good? This cannot be undone."),
                    tr("Empty Trash"),
                    () => desk.trashAction("empty")
                )
            })
        }
        contextMenu.show(entries, item, x, y)
    }

    function openItemMenu(entry, item, x, y) {
        desk.closeGlance()
        const p = entry.path
        const entries = [
            { text: "Open", icon: "document-open-symbolic", run: () => desk.itemAction("open", p, "") }
        ]
        if (entry.folder) {
            entries.push({ text: "Open terminal here", icon: "utilities-terminal-symbolic",
                run: () => desk.itemAction("terminal", p, "") })
            if (desk.canPaste) {
                entries.push({ text: "Paste into folder", icon: "edit-paste-symbolic",
                    run: () => desk.itemAction("paste", p, "") })
            }
        }
        entries.push(
            { separator: true },
            { text: "Cut", icon: "edit-cut-symbolic", run: () => desk.itemAction("cut", p, "") },
            { text: "Copy", icon: "edit-copy-symbolic", run: () => desk.itemAction("copy", p, "") },
            { text: "Duplicate", icon: "edit-copy-symbolic", run: () => desk.itemAction("duplicate", p, "") },
            { text: "Rename…  (F2)", icon: "document-edit-symbolic", run: () => win.renameEntry(entry) },
            { text: "Copy path", icon: "edit-copy-symbolic", run: () => {
                const s = desk.itemAction("copy_path", p, "")
                if (s) copyText(s)
            } },
            { separator: true },
            { text: "Move to Trash", icon: "user-trash-symbolic", run: () => desk.itemAction("trash", p, "") },
            {
                text: "Delete for good",
                icon: "edit-delete-symbolic",
                danger: true,
                run: () => confirmPopup.show(
                    tr("Delete for good"),
                    tr("Delete “{name}” for good? This cannot be undone.").replace("{name}", entry.name),
                    tr("Delete"),
                    () => desk.itemAction("delete_forever", p, "")
                )
            },
            { separator: true },
            { text: "Properties", icon: "document-properties-symbolic", run: () => {
                desk.loadProperties(p)
                propsPopup.open()
            } }
        )
        contextMenu.show(entries, item, x, y)
    }

    property var addedApps: ({})

    // The icons picked with a click, Ctrl+click or a box drawn around them, by path (the Trash
    // is never picked). F2 renames when one is picked; Delete and Enter act on all of them.
    property var picked: ({})
    function isPicked(path) { return path !== "" && !!picked[path] }
    function pickOnly(path) { const s = {}; if (path !== "") s[path] = true; picked = s }
    function togglePick(path) {
        if (path === "") return
        const s = Object.assign({}, picked)
        if (s[path]) delete s[path]; else s[path] = true
        picked = s
    }
    function clearPicks() { if (Object.keys(picked).length) picked = ({}) }
    function pickedEntries() { return win.icons.filter(i => !i.is_trash && !!picked[i.path]) }
    function selectedEntry() { const all = pickedEntries(); return all.length === 1 ? all[0] : undefined }

    // Icons being dragged, by index, and how far. They move together and drop together.
    property var dragSet: ({})
    property real dragDx: 0
    property real dragDy: 0
    property bool dragging: false
    property int dragLead: -1
    // The folder or Trash the dragged icons would go into, lit up while they are over it.
    readonly property int dropTarget: {
        if (!dragging || dragLead < 0 || dragLead >= icons.length) return -1
        const lead = icons[dragLead]
        if (!lead) return -1
        // The middle of the icon under the pointer, as the drop works it out (cells of 104 x 100).
        const midX = lead.x + dragDx + 52
        const midY = lead.y + dragDy + 40
        for (let n = 0; n < icons.length; n++) {
            const i = icons[n]
            if (dragSet[n] || !(i.folder || i.is_trash)) continue
            if (i.is_trash && lead.is_trash) continue
            if (midX >= i.x && midX < i.x + 104 && midY >= i.y && midY < i.y + 100) return n
        }
        return -1
    }

    // Nothing stays picked once another window is in front.
    onActiveChanged: if (!active) clearPicks()
    onIconsChanged: {
        dragging = false
        dragLead = -1
        dragSet = ({})
        dragDx = 0
        dragDy = 0
    }
    function renameEntry(entry) {
        promptPopup.show(tr("Rename"), entry.key, tr("Rename"), val => desk.itemAction("rename", entry.path, val))
    }

    Item {
        id: canvas
        anchors.fill: parent
        focus: true

        Keys.onPressed: (event) => {
            const all = win.pickedEntries()
            if (event.key === Qt.Key_Escape) {
                win.clearPicks()
                desk.closeGlance()
            } else if (event.key === Qt.Key_A && (event.modifiers & Qt.ControlModifier)) {
                const s = {}
                for (const i of win.icons) if (!i.is_trash) s[i.path] = true
                win.picked = s
            } else if (all.length === 0) {
                return
            } else if (event.key === Qt.Key_F2) {
                if (all.length === 1) win.renameEntry(all[0])
            } else if (event.key === Qt.Key_Delete) {
                if (event.modifiers & Qt.ShiftModifier) {
                    const what = all.length === 1
                        ? tr("Delete “{name}” for good? This cannot be undone.").replace("{name}", all[0].name)
                        : tr("Delete {n} items for good? This cannot be undone.").replace("{n}", all.length)
                    confirmPopup.show(tr("Delete for good"), what, tr("Delete"),
                        () => all.forEach(e => desk.itemAction("delete_forever", e.path, "")))
                } else {
                    all.forEach(e => desk.itemAction("trash", e.path, ""))
                }
                win.clearPicks()
            } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                all.forEach(e => desk.itemAction("open", e.path, ""))
            } else {
                return
            }
            event.accepted = true
        }

        // On empty space: a click clears the picks and closes the glance card, a drag draws a
        // box that picks every icon it touches (Ctrl adds to the picks), a right-click opens the menu.
        MouseArea {
            id: bandArea
            anchors.fill: parent
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            preventStealing: true
            property point from: Qt.point(0, 0)
            property bool banding: false
            property var before: ({})
            onPressed: (mouse) => {
                canvas.forceActiveFocus()
                if (mouse.button === Qt.RightButton) {
                    win.clearPicks()
                    win.openBackgroundMenu(mouse.x, mouse.y)
                    return
                }
                from = Qt.point(mouse.x, mouse.y)
                banding = false
                before = (mouse.modifiers & Qt.ControlModifier) ? Object.assign({}, win.picked) : ({})
            }
            onPositionChanged: (mouse) => {
                if (!(mouse.buttons & Qt.LeftButton))
                    return
                if (!banding) {
                    if (Math.hypot(mouse.x - from.x, mouse.y - from.y) < 6)
                        return
                    banding = true
                    desk.closeGlance()
                }
                band.x = Math.min(from.x, mouse.x)
                band.y = Math.min(from.y, mouse.y)
                band.width = Math.abs(mouse.x - from.x)
                band.height = Math.abs(mouse.y - from.y)
                const s = Object.assign({}, before)
                for (const i of win.icons) {
                    if (i.is_trash) continue
                    if (i.x < band.x + band.width && i.x + 96 > band.x
                            && i.y < band.y + band.height && i.y + 92 > band.y)
                        s[i.path] = true
                }
                win.picked = s
            }
            onReleased: (mouse) => {
                if (mouse.button !== Qt.LeftButton)
                    return
                if (banding) {
                    banding = false
                    return
                }
                win.clearPicks()
                desk.closeGlance()
            }
        }

        Rectangle {
            id: band
            visible: bandArea.banding
            z: 25
            radius: 4
            color: look.alpha(look.accent, 0.18)
            border.width: 1
            border.color: look.accent
        }

        // Desktop icons on the grid.
        Repeater {
            model: win.icons
            delegate: Item {
                id: tile
                required property var modelData
                required property int index

                readonly property bool dragging: win.dragging && !!win.dragSet[index]
                readonly property bool chosen: win.isPicked(modelData.path)
                property real startX: 0
                property real startY: 0
                property bool pressedPicked: false

                x: modelData.x + (dragging ? win.dragDx : 0)
                y: modelData.y + (dragging ? win.dragDy : 0)
                width: 96
                height: 92
                z: dragging ? 20 : 1

                Rectangle {
                    anchors.fill: parent
                    radius: 12
                    readonly property bool picked: tile.chosen
                    readonly property bool target: win.dropTarget === tile.index
                    // Dragged icons go without their box, so the folder or Trash under them shows lit up.
                    opacity: tile.dragging ? 0.85 : 1
                    color: target ? look.alpha(look.accent, 0.45)
                        : tile.dragging ? "transparent"
                        : picked ? look.alpha(look.accent, 0.25)
                        : iconMouse.containsMouse ? look.alpha(look.bg, 0.55) : "transparent"
                    border.width: target ? 2 : picked && !tile.dragging ? 1 : 0
                    border.color: look.alpha(look.accent, 0.55)
                    scale: tile.dragging ? 1.05 : 1.0
                    Behavior on scale { NumberAnimation { duration: 100 } }

                    Column {
                        anchors.centerIn: parent
                        width: parent.width - 8
                        spacing: 4
                        StoreIcon {
                            anchors.horizontalCenter: parent.horizontalCenter
                            icon: tile.modelData.icon || "text-x-generic"
                            size: 48
                        }
                        Text {
                            width: parent.width
                            text: tile.modelData.name
                            color: "#ECEFF4"
                            horizontalAlignment: Text.AlignHCenter
                            elide: Text.ElideRight
                            maximumLineCount: 2
                            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                            font.weight: Font.Medium
                            style: Text.Outline
                            styleColor: "#AA000000"
                        }
                    }
                }

                MouseArea {
                    id: iconMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    cursorShape: tile.dragging ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                    preventStealing: true

                    onPressed: (mouse) => {
                        canvas.forceActiveFocus()
                        const path = tile.modelData.is_trash ? "" : tile.modelData.path
                        if (mouse.button === Qt.RightButton) {
                            // Right-clicking outside the picks picks just this one.
                            if (!tile.chosen)
                                win.pickOnly(path)
                            if (tile.modelData.is_trash)
                                win.openTrashMenu(tile, mouse.x, mouse.y)
                            else
                                win.openItemMenu(tile.modelData, tile, mouse.x, mouse.y)
                            mouse.accepted = true
                            return
                        }
                        // Pressing a picked icon keeps the others picked, so they can be dragged
                        // together; a click without a drag narrows the picks on release.
                        tile.pressedPicked = tile.chosen
                        if (!tile.chosen && !(mouse.modifiers & Qt.ControlModifier))
                            win.pickOnly(path)
                        const pt = tile.mapToItem(canvas, mouse.x, mouse.y)
                        tile.startX = pt.x
                        tile.startY = pt.y
                    }

                    onPositionChanged: (mouse) => {
                        if (!(mouse.buttons & Qt.LeftButton))
                            return
                        const pt = tile.mapToItem(canvas, mouse.x, mouse.y)
                        const dx = pt.x - tile.startX
                        const dy = pt.y - tile.startY
                        if (!win.dragging) {
                            if (Math.hypot(dx, dy) < 8)
                                return
                            // The Trash moves alone; a file takes every picked icon with it.
                            const set = {}
                            set[tile.index] = true
                            if (!tile.modelData.is_trash)
                                win.icons.forEach((i, n) => { if (win.isPicked(i.path)) set[n] = true })
                            win.dragSet = set
                            win.dragLead = tile.index
                            win.dragging = true
                            desk.closeGlance()
                        }
                        win.dragDx = dx
                        win.dragDy = dy
                    }

                    onReleased: (mouse) => {
                        if (mouse.button !== Qt.LeftButton)
                            return
                        if (win.dragging) {
                            const many = Object.keys(win.dragSet).length > 1
                            const midX = tile.x + 52
                            const midY = tile.y + 40
                            const paths = win.icons.filter((i, n) => !!win.dragSet[n]).map(i => i.path)
                            win.dragging = false
                            win.dragLead = -1
                            win.dragDx = win.dragDy = 0
                            win.dragSet = ({})
                            if (many)
                                desk.dropIcons(JSON.stringify(paths), tile.modelData.path, midX, midY)
                            else
                                desk.dropIcon(tile.index, midX, midY)
                        } else if (mouse.modifiers & Qt.ControlModifier) {
                            win.togglePick(tile.modelData.is_trash ? "" : tile.modelData.path)
                        } else {
                            win.pickOnly(tile.modelData.is_trash ? "" : tile.modelData.path)
                            desk.clickIcon(tile.index)
                        }
                    }

                    onCanceled: {
                        win.dragging = false
                        win.dragLead = -1
                        win.dragDx = win.dragDy = 0
                        win.dragSet = ({})
                    }
                }

                ToolTip.visible: iconMouse.containsMouse && !tile.dragging
                ToolTip.text: tile.modelData.name
                ToolTip.delay: 600
            }
        }

        // Folder glance card floating beside the clicked folder icon.
        Rectangle {
            id: glanceCard
            visible: !!win.glance.visible
            x: win.glance.x || 0
            y: win.glance.y || 0
            z: 30
            width: 300
            height: glanceCol.implicitHeight + 24
            radius: 16
            color: look.alpha(look.panel, 0.96)
            border.width: look.contrast ? 2 : 1
            border.color: look.contrast ? look.text : look.alpha(look.accent, 0.35)

            MouseArea { anchors.fill: parent }

            ColumnLayout {
                id: glanceCol
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 12
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    StoreIcon { icon: win.glance.icon || "folder"; size: 20 }
                    Text {
                        Layout.fillWidth: true
                        text: win.glance.title || ""
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(14 * look.textScale)
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    Rectangle {
                        Layout.preferredWidth: 24
                        Layout.preferredHeight: 24
                        radius: 12
                        color: closeArea.containsMouse ? look.alpha(look.accent, 0.18) : "transparent"
                        IconImage {
                            anchors.centerIn: parent
                            name: "window-close-symbolic"
                            width: 14; height: 14
                            sourceSize: Qt.size(14, 14)
                            color: look.text
                        }
                        MouseArea {
                            id: closeArea
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: desk.closeGlance()
                        }
                    }
                }

                Text {
                    Layout.fillWidth: true
                    text: win.glance.count_text || ""
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * look.textScale)
                }

                Repeater {
                    model: win.glance.items || []
                    delegate: Rectangle {
                        id: gRow
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredHeight: 30
                        radius: 8
                        color: gArea.containsMouse ? look.alpha(look.raised, 0.85) : "transparent"
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            spacing: 8
                            StoreIcon { icon: gRow.modelData.icon || "text-x-generic"; size: 18 }
                            Text {
                                Layout.fillWidth: true
                                text: gRow.modelData.name
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                elide: Text.ElideRight
                            }
                        }
                        MouseArea {
                            id: gArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                desk.openItem(gRow.modelData.path, !!gRow.modelData.folder, !!gRow.modelData.launcher)
                                desk.closeGlance()
                            }
                        }
                    }
                }

                StoreButton {
                    Layout.fillWidth: true
                    Layout.topMargin: 4
                    shell: look
                    primary: true
                    text: win.tr("Open in Files")
                    onClicked: {
                        const p = win.glance.path || ""
                        desk.closeGlance()
                        if (p) desk.openItem(p, true, false)
                    }
                }
            }
        }
    }

    // ---- Confirmation dialog (Empty Trash / Delete for good)
    StoreDialog {
        id: confirmPopup
        shell: look
        danger: true
        property var callback: null
        function show(t, msg, okText, fn) {
            title = t
            text = msg
            accept = okText
            callback = fn
            open()
        }
        onAccepted: if (callback) callback()
    }

    // ---- Error dialog
    StoreDialog {
        id: errDialog
        shell: look
        title: win.tr("Something went wrong")
        accept: win.tr("OK")
        onClosed: desk.clearError()
    }

    // ---- Text prompt (Rename / New folder / New text file)
    Popup {
        id: promptPopup
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: 400
        modal: true
        focus: true
        padding: 20
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

        property string titleText: ""
        property string okText: ""
        property var callback: null

        function show(title, initial, okLabel, fn) {
            titleText = title
            okText = okLabel
            callback = fn
            promptInput.text = initial
            open()
            promptInput.forceActiveFocus()
            promptInput.selectAll()
        }

        function submit() {
            const val = promptInput.text.trim()
            if (val === "") return
            close()
            if (callback) callback(val)
        }

        Overlay.modal: Rectangle { color: "#66000000" }
        background: Rectangle {
            radius: 16
            color: look.panel
            border.width: look.contrast ? 2 : 1
            border.color: look.alpha(look.accent, 0.35)
        }
        contentItem: ColumnLayout {
            spacing: 14
            Text {
                Layout.fillWidth: true
                text: promptPopup.titleText
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(16 * look.textScale)
                font.weight: Font.Bold
            }
            TextField {
                id: promptInput
                Layout.fillWidth: true
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                leftPadding: 12; rightPadding: 12; topPadding: 8; bottomPadding: 8
                background: Rectangle {
                    radius: 10
                    color: look.bg
                    border.width: 1
                    border.color: promptInput.activeFocus ? look.accent : look.border
                }
                onAccepted: promptPopup.submit()
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 8
                StoreButton { shell: look; text: win.tr("Cancel"); onClicked: promptPopup.close() }
                StoreButton { shell: look; primary: true; text: promptPopup.okText; onClicked: promptPopup.submit() }
            }
        }
    }

    // ---- Add app to desktop picker
    Popup {
        id: addAppPopup
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: 420
        height: 480
        modal: true
        focus: true
        padding: 18
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

        readonly property var filteredApps: {
            const q = appSearch.text.trim().toLowerCase()
            return win.apps.filter(a => q === "" || a.name.toLowerCase().indexOf(q) >= 0)
        }

        Overlay.modal: Rectangle { color: "#66000000" }
        background: Rectangle {
            radius: 16
            color: look.panel
            border.width: look.contrast ? 2 : 1
            border.color: look.alpha(look.accent, 0.35)
        }
        contentItem: ColumnLayout {
            spacing: 10
            RowLayout {
                Layout.fillWidth: true
                Text {
                    Layout.fillWidth: true
                    text: win.tr("Add app to desktop")
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(16 * look.textScale)
                    font.weight: Font.Bold
                }
                StoreButton { shell: look; text: win.tr("Close"); onClicked: addAppPopup.close() }
            }
            TextField {
                id: appSearch
                Layout.fillWidth: true
                placeholderText: win.tr("Search apps")
                placeholderTextColor: look.dim
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                leftPadding: 12; rightPadding: 12; topPadding: 8; bottomPadding: 8
                background: Rectangle {
                    radius: 10
                    color: look.bg
                    border.width: 1
                    border.color: appSearch.activeFocus ? look.accent : look.border
                }
            }
            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 2
                model: addAppPopup.filteredApps
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                delegate: Rectangle {
                    id: appRow
                    required property var modelData
                    readonly property bool isAdded: !!win.addedApps[modelData.id]
                    width: ListView.view ? ListView.view.width - 6 : 360
                    height: 40
                    radius: 10
                    color: isAdded ? look.alpha(look.accent, 0.22)
                        : appRowArea.containsMouse ? look.alpha(look.raised, 0.8) : "transparent"
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        spacing: 10
                        StoreIcon { icon: appRow.modelData.icon || "application-x-executable"; size: 26 }
                        Text {
                            Layout.fillWidth: true
                            text: appRow.modelData.name
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                            elide: Text.ElideRight
                        }
                        Text {
                            visible: appRow.isAdded
                            text: win.tr("Added")
                            color: look.accent
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }
                    }
                    MouseArea {
                        id: appRowArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            desk.addApp(appRow.modelData.id)
                            const copy = Object.assign({}, win.addedApps)
                            copy[appRow.modelData.id] = true
                            win.addedApps = copy
                        }
                    }
                }
            }
            Text {
                Layout.fillWidth: true
                text: win.tr("Click an app to add it. Add as many as you like.")
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                wrapMode: Text.WordWrap
            }
        }
    }

    // ---- Properties dialog
    Popup {
        id: propsPopup
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: 440
        modal: true
        focus: true
        padding: 20
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

        Overlay.modal: Rectangle { color: "#66000000" }
        background: Rectangle {
            radius: 16
            color: look.panel
            border.width: look.contrast ? 2 : 1
            border.color: look.alpha(look.accent, 0.35)
        }

        component PropLine: RowLayout {
            property string label: ""
            property string value: ""
            Layout.fillWidth: true
            visible: value !== ""
            spacing: 12
            Text {
                Layout.preferredWidth: 80
                text: parent.label
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
            }
            TextEdit {
                Layout.fillWidth: true
                text: parent.value
                readOnly: true
                selectByMouse: true
                wrapMode: TextEdit.WrapAnywhere
                color: look.text
                selectionColor: look.alpha(look.accent, 0.45)
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
            }
        }

        contentItem: ColumnLayout {
            spacing: 10
            Text {
                Layout.fillWidth: true
                text: win.props.name || ""
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(16 * look.textScale)
                font.weight: Font.Bold
                elide: Text.ElideMiddle
            }
            PropLine { label: win.tr("Kind"); value: win.props.kind || "" }
            PropLine { label: win.tr("In"); value: win.props.folder || "" }
            PropLine { label: win.tr("Size"); value: win.props.size || "" }
            PropLine { label: win.tr("Changed"); value: win.props.changed || "" }
            PropLine { label: win.tr("Link to"); value: win.props.link || "" }
            CheckBox {
                id: runnableCheck
                visible: !!win.props.file
                checked: !!win.props.runnable
                text: win.tr("Allow running this file as a program")
                onToggled: desk.setRunnable(win.props.path || "", checked)
                contentItem: Text {
                    leftPadding: runnableCheck.indicator.width + 8
                    text: runnableCheck.text
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    verticalAlignment: Text.AlignVCenter
                }
            }
            StoreButton {
                Layout.alignment: Qt.AlignRight
                shell: look
                primary: true
                text: win.tr("Close")
                onClicked: propsPopup.close()
            }
        }
    }
}
