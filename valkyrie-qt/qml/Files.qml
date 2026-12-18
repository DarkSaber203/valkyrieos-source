import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Files. FilesModel (src/browser.rs) knows the tabs, what is in each place and what menus offer;
// this draws them, keeps the selection, and sends what is chosen back as actions.
Window {
    id: win

    property var tabList: JSON.parse(browser.tabs || "[]")
    property var placeInfo: JSON.parse(browser.place || "{}")
    property var itemList: JSON.parse(browser.items || "[]")
    property var sideInfo: JSON.parse(browser.sidebar || "{}")
    property var netInfo: JSON.parse(browser.network || "{}")
    property var detailInfo: ({})

    // The selection, by path; replaced as a whole so bindings notice.
    property var picked: ({})
    property int anchorIndex: -1
    // Ctrl+F showed the sidebar in a narrow window, for its search field.
    property bool sidebarAsked: false
    readonly property bool roomForSidebar: browser.filesSidebarVisible && (width >= 560 || sidebarAsked)
    readonly property bool roomForDetails: browser.filesDetailsVisible && width >= 780 && placeInfo.kind !== "network"
    readonly property bool recursiveSearchActive: placeInfo.kind === "folder" && !placeInfo.remote
        && browser.filesSearchRecursive && sidebar.searchField.text !== ""
    property bool editingPath: false
    property bool splitView: false
    property bool splitRightInitialized: false
    property bool splitRightActive: false
    property int searchProgressValue: 0
    property string pendingStatusAnnouncement: ""
    property bool closeAfterTransfer: false
    property var conflictQueue: []
    readonly property var conflictInfo: conflictQueue.length ? JSON.parse(conflictQueue[0].transferConflicts || "{}") : ({})
    readonly property bool maximized: visibility === Window.Maximized
    readonly property bool anyTransferRunning: browser.transferRunning || splitBrowser.transferRunning
        || browser.transferConflicts !== "" || splitBrowser.transferConflicts !== ""
    readonly property bool anyTransferQueued: browser.transferQueueCount > 0 || splitBrowser.transferQueueCount > 0

    title: (placeInfo.name || "") + " — Yggdrasil"
    width: 1040
    height: 620
    minimumWidth: 380
    minimumHeight: 360
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint
    onClosing: close => {
        if (vaultDialog.working) {
            close.accepted = false
        } else if (anyTransferRunning || anyTransferQueued) {
            close.accepted = false
            closeAfterTransfer = false
            closeDuringTransfer.open()
        } else {
            browser.saveSession()
        }
    }

    Shell { id: look }
    FilesModel { id: browser }
    FilesModel { id: splitBrowser }
    Component.onCompleted: {
        if (Qt.application.arguments.indexOf("--vaults") !== -1)
            Qt.callLater(() => vaultDialog.show([]))
    }
    Timer {
        id: accessibleStatusTimer
        interval: 2000
        repeat: false
        onTriggered: {
            const message = win.pendingStatusAnnouncement
            win.pendingStatusAnnouncement = ""
            if (message.trim() !== "")
                win.contentItem.Accessible.announce(message, Accessible.Polite)
            if (message.trim() !== "" && (browser.transferRunning || splitBrowser.transferRunning || win.recursiveSearchActive))
                start()
        }
    }
    /// The model, by a name no child's own `browser` property hides.
    readonly property var filesModel: browser

    function tr(text) { return look.tr(text) }

    function queueConflict(model) {
        if (!conflictQueue.includes(model))
            conflictQueue = conflictQueue.concat([model])
        if (!transferConflictDialog.visible)
            transferConflictDialog.open()
    }

    function answerConflict(choice) {
        const model = conflictQueue.length ? conflictQueue[0] : null
        conflictQueue = conflictQueue.slice(1)
        transferConflictDialog.close()
        if (model)
            model.resolveTransferConflict(choice)
        if (conflictQueue.length)
            Qt.callLater(() => transferConflictDialog.open())
    }

    function toggleSplitView() {
        if (!splitRightInitialized) {
            let path = placeInfo.kind === "folder" ? placeInfo.path : ""
            if (path === "" && sideInfo.places && sideInfo.places.length > 0)
                path = sideInfo.places[0].path
            if (path !== "")
                splitBrowser.go(path)
            splitRightInitialized = true
        }
        if (splitView) {
            const keepRight = browser.filesSplitClose === "right"
                || (browser.filesSplitClose === "active" && splitRightActive)
            if (keepRight) {
                const right = JSON.parse(splitBrowser.place || "{}")
                if (right.kind === "folder" && right.path) browser.go(right.path)
                else if (right.kind === "trash") browser.goTrash()
                else if (right.kind === "network") browser.goNetwork()
            }
            splitRightActive = false
        }
        splitView = !splitView
    }

    function sendToSplit(move) {
        const paths = pickedPaths()
        if (!splitView || paths.length === 0 || placeInfo.kind !== "folder"
                || JSON.parse(splitBrowser.place || "{}").kind !== "folder")
            return
        // Straight to the other pane's folder, as a drop would: the clipboard is left alone.
        splitBrowser.act("drop", JSON.stringify(paths),
                         JSON.stringify({ to: JSON.parse(splitBrowser.place).path, copy: !move }))
    }

    function finishCloseAfterTransfers() {
        if (closeAfterTransfer && !anyTransferRunning && !anyTransferQueued) {
            closeAfterTransfer = false
            win.close()
        }
    }

    // ---- The selection

    function pickedPaths() { return itemList.filter(i => picked[i.path]).map(i => i.path) }
    function pickedCount() { return Object.keys(picked).length }
    function setPicked(paths) {
        const next = {}
        for (const p of paths)
            next[p] = true
        picked = next
    }
    function selectOnly(index) {
        if (index < 0 || index >= itemList.length)
            return
        setPicked([itemList[index].path])
        anchorIndex = index
        grid.currentIndex = index
    }
    function toggle(index) {
        const next = Object.assign({}, picked)
        const path = itemList[index].path
        if (next[path])
            delete next[path]
        else
            next[path] = true
        picked = next
        anchorIndex = index
        grid.currentIndex = index
    }
    function selectRange(index) {
        const from = Math.max(0, Math.min(anchorIndex < 0 ? index : anchorIndex, index))
        const to = Math.max(anchorIndex < 0 ? index : anchorIndex, index)
        setPicked(itemList.slice(from, to + 1).map(i => i.path))
        grid.currentIndex = index
    }
    function selectAll() { setPicked(itemList.map(i => i.path)) }
    function selectNone() { picked = ({}); anchorIndex = -1 }

    onPickedChanged: updateDetails()
    function updateDetails() { detailInfo = JSON.parse(browser.details(JSON.stringify(pickedPaths()))) }

    // A new place starts with nothing selected; reading the same place again keeps what still
    // exists, or selects what the last action made.
    property string shownPath: ""
    Connections {
        target: browser
        function onRevisionChanged() {
            const here = win.placeInfo.kind + ":" + win.placeInfo.path
            const chosen = JSON.parse(browser.chosen || "[]")
            if (chosen.length > 0) {
                win.setPicked(chosen)
                browser.chosen = "[]"
                const at = win.itemList.findIndex(i => i.path === chosen[0])
                if (at >= 0) {
                    grid.currentIndex = at
                    grid.positionViewAtIndex(at, GridView.Contain)
                }
            } else if (here !== win.shownPath) {
                win.selectNone()
                grid.positionViewAtBeginning()
            } else {
                win.setPicked(win.pickedPaths())
            }
            win.shownPath = here
            win.updateDetails()
        }
        function onPlaceChanged() {
            win.sidebarAsked = false
            if (sidebar.searchField.text !== "")
                sidebar.searchField.text = ""
            if (win.placeInfo.kind === "network")
                Qt.callLater(network.focusAddress)
            else
                grid.forceActiveFocus()
        }
        // Before connecting: trust a computer not seen before, or its password.
        function onQuestionChanged() {
            if (browser.question === "")
                return
            const question = JSON.parse(browser.question)
            browser.question = ""
            if (question.kind === "trust")
                ask.show({ title: question.title, text: question.text, detail: question.detail, value: null, accept: win.tr("Trust and connect") },
                    () => browser.trust(question.address))
            else
                ask.show({ title: question.title, text: question.text, value: "", secret: true, accept: win.tr("Connect") },
                    password => browser.connectWith(question.address, password))
        }
        function onMessageChanged() {
            if (browser.message !== "" && browser.message !== "{}")
                message.open()
        }
        function onTransferRunningChanged() {
            win.finishCloseAfterTransfers()
        }
        function onTransferQueueCountChanged() {
            win.finishCloseAfterTransfers()
        }
        function onTransferConflictsChanged() {
            if (browser.transferConflicts !== "") win.queueConflict(browser)
        }
    }
    Connections {
        target: splitBrowser
        function onTransferRunningChanged() { win.finishCloseAfterTransfers() }
        function onTransferQueueCountChanged() { win.finishCloseAfterTransfers() }
        function onTransferConflictsChanged() {
            if (splitBrowser.transferConflicts !== "") win.queueConflict(splitBrowser)
        }
        function onMessageChanged() {
            if (splitBrowser.message !== "" && splitBrowser.message !== "{}") {
                browser.message = splitBrowser.message
                splitBrowser.message = ""
            }
        }
    }

    Timer { interval: 3000; running: true; repeat: true; onTriggered: browser.poll() }
    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }
    Timer {
        interval: 200
        running: browser.loading && win.recursiveSearchActive
        repeat: true
        onTriggered: win.searchProgressValue = browser.searchProgress()
    }

    // ---- Menus and actions

    ValkyrieMenu { id: menu; shell: look }

    function showMenu(json, paths, extra, item, x, y) {
        const entries = JSON.parse(json).map(e => e.separator ? e : {
            text: e.text, icon: e.icon, danger: !!e.danger, enabled: e.enabled !== false,
            run: () => win.doAction(e, paths, extra)
        })
        menu.show(entries, item, x, y)
    }

    function doAction(entry, paths, extra) {
        switch (entry.action) {
        case "open_with": openWith.show(paths); return
        case "properties": properties.show(paths[0]); return
        case "properties_here": properties.show(placeInfo.path); return
        case "select_all": selectAll(); return
        case "unplug": run("unplug", [], driveObject(paths[0]) || extra); return
        case "unlock": unlockDrive(extra); return
        case "vaults": vaultDialog.show([]); return
        case "move_to_vault": vaultDialog.show(paths); return
        }
        if (entry.action === "delete" && !entry.forceConfirm && !browser.filesConfirmDelete) {
            run(entry.action, paths, extra || "")
            return
        }
        if (entry.action === "empty_trash" && !browser.filesConfirmEmptyTrash) {
            run(entry.action, paths, extra || "")
            return
        }
        if (entry.ask)
            ask.show(entry.ask, answer => run(entry.action, paths, answer))
        else
            run(entry.action, paths, extra || "")
    }

    function run(action, paths, answer) {
        if (action === "trash" && browser.filesConfirmTrash) {
            confirmAction.show(win.tr("Move to Trash?"), win.tr("The selected items will be moved to the Trash."),
                              () => runNow(action, paths, answer))
            return
        }
        runNow(action, paths, answer)
    }

    function runNow(action, paths, answer) {
        const result = JSON.parse(browser.act(action, JSON.stringify(paths), answer || ""))
        if (result.copy)
            copyText(result.copy)
    }

    // ---- Drag and drop: choose what happens when local files are dropped on a folder.
    function urlsFor(tile) {
        const paths = tile.chosen ? Object.keys(picked) : [tile.modelData.path]
        return paths.map(p => "file://" + encodeURI(p).replace(/#/g, "%23").replace(/\?/g, "%3F"))
    }
    function droppedPaths(drop) {
        return (drop.urls || []).map(u => u.toString()).filter(u => u.startsWith("file://"))
            .map(u => decodeURIComponent(u.slice(7)))
    }
    function dropOn(drop, folder) {
        const paths = droppedPaths(drop)
        if (paths.length === 0 || folder === "" || paths.indexOf(folder) >= 0)
            return
        drop.accept(Qt.MoveAction)
        const names = paths.map(path => path.split("/").filter(part => part.length).pop()).join(", ")
        confirmAction.chooseTransfer(names, folder, paths)
    }
    function dropInTrash(drop) {
        const paths = droppedPaths(drop)
        if (paths.length === 0)
            return
        drop.accept(Qt.MoveAction)
        run("trash", paths, "")
    }

    function driveObject(path) {
        const found = (sideInfo.drives || []).find(d => d.path === path)
        return found && found.object ? found.object : ""
    }

    function unlockDrive(object) {
        ask.show({ title: win.tr("Unlock encrypted drive"),
                   text: win.tr("Enter the passphrase to open this drive."),
                   value: "", secret: true, accept: win.tr("Unlock") },
            passphrase => browser.unlock(object, passphrase))
    }

    TextEdit { id: clipboard; visible: false }
    function copyText(text) {
        clipboard.text = text
        clipboard.selectAll()
        clipboard.copy()
    }

    // The same actions from the keyboard, on what is selected.
    function key(action) {
        const paths = pickedPaths()
        if (action === "delete" || action === "rename") {
            if (paths.length === 0)
                return
            const found = JSON.parse(browser.itemMenu(JSON.stringify(paths))).find(e => e.action === action)
            if (found)
                doAction(found, paths, "")
            return
        }
        run(action, paths, "")
    }

    function openItemMenu(item, x, y) {
        const paths = pickedPaths()
        if (paths.length > 0)
            showMenu(browser.itemMenu(JSON.stringify(paths)), paths, "", item, x, y)
        else
            showMenu(browser.backgroundMenu(), [], "", item, x, y)
    }

    // Keys that work everywhere, even while typing.
    Shortcut { sequence: "Ctrl+T"; onActivated: browser.newTab("") }
    Shortcut { sequence: "Ctrl+W"; onActivated: if (!browser.closeTab(browser.current)) win.close() }
    Shortcut { sequence: "Ctrl+H"; onActivated: win.run("toggle_hidden", [], "") }
    Shortcut { sequence: "Ctrl+B"; onActivated: browser.setPreference("sidebar_visible", browser.filesSidebarVisible ? "false" : "true") }
    Shortcut { sequence: "Ctrl+Shift+B"; onActivated: browser.setPreference("details_visible", browser.filesDetailsVisible ? "false" : "true") }
    Shortcut { sequence: "Ctrl+L"; onActivated: { locationEditor.text = win.placeInfo.path || ""; win.editingPath = true; locationEditor.forceActiveFocus(); locationEditor.selectAll() } }
    Shortcut { sequence: "F5"; onActivated: win.run("refresh", [], "") }
    // A text field that has focus keeps its own Ctrl+Z: Qt gives it the key first.
    Shortcut { sequence: StandardKey.Undo; enabled: browser.canUndo && !browser.transferRunning; onActivated: browser.undo() }
    Shortcut { sequence: "F3"; onActivated: win.toggleSplitView() }
    Shortcut { sequence: "Alt+Left"; onActivated: browser.back() }
    Shortcut { sequence: "Alt+Up"; onActivated: browser.up() }
    Shortcut { sequence: "Alt+Right"; onActivated: browser.forward() }
    Shortcut {
        sequence: "Ctrl+F"
        onActivated: {
            win.sidebarAsked = true
            sidebar.searchField.forceActiveFocus()
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: win.maximized ? 0 : 18
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: win.maximized ? 0 : (look.contrast ? 2 : 1)
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
        clip: true

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 1
            spacing: 0

            // ---- Title bar with the tabs
            WindowBar {
                id: bar
                Layout.fillWidth: true
                shell: look
                window: win
                title: ""

                Flickable {
                    anchors.fill: parent
                    contentWidth: tabRow.implicitWidth
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    interactive: contentWidth > width
                    Row {
                        id: tabRow
                        height: parent.height
                        spacing: 4
                        Repeater {
                            model: win.tabList
                            delegate: Rectangle {
                                id: tab
                                required property var modelData
                                required property int index
                                readonly property bool current: index === browser.current
                                height: 34
                                width: Math.min(220, tabContent.implicitWidth + 24)
                                radius: 12
                                color: current ? look.alpha(look.accent, 0.22) : tabArea.containsMouse ? look.alpha(look.raised, 0.9) : look.alpha(look.raised, 0.5)
                                RowLayout {
                                    id: tabContent
                                    anchors.fill: parent
                                    anchors.leftMargin: 12
                                    anchors.rightMargin: 6
                                    spacing: 6
                                    IconImage {
                                        name: tab.modelData.icon
                                        Layout.preferredWidth: 16
                                        Layout.preferredHeight: 16
                                        sourceSize: Qt.size(16, 16)
                                        color: tab.current ? look.accent : look.text
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        Layout.maximumWidth: 150
                                        text: tab.modelData.name
                                        color: look.text
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(13 * look.textScale)
                                        font.weight: tab.current ? Font.DemiBold : Font.Normal
                                        elide: Text.ElideRight
                                    }
                                    AbstractButton {
                                        id: closeTabButton
                                        visible: win.tabList.length > 1
                                        Layout.preferredWidth: 20
                                        Layout.preferredHeight: 20
                                        z: 2
                                        contentItem: IconImage {
                                            name: "window-close-symbolic"
                                            sourceSize: Qt.size(12, 12)
                                            color: look.dim
                                        }
                                        background: Rectangle { radius: 10; color: closeTabButton.hovered ? look.alpha(look.text, 0.12) : "transparent" }
                                        onClicked: if (!browser.closeTab(tab.index)) win.close()
                                        Accessible.name: win.tr("Close tab")
                                    }
                                }
                                MouseArea {
                                    id: tabArea
                                    anchors.fill: parent
                                    anchors.rightMargin: win.tabList.length > 1 ? 28 : 0
                                    hoverEnabled: true
                                    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
                                    onClicked: mouse => {
                                        if (mouse.button === Qt.MiddleButton) {
                                            if (!browser.closeTab(tab.index))
                                                win.close()
                                        } else if (mouse.button === Qt.RightButton) {
                                            menu.show([
                                                { text: "New tab", icon: "tab-new-symbolic", run: () => browser.newTab("") },
                                                { text: "Duplicate tab", icon: "edit-copy-symbolic", run: () => browser.duplicateTab(tab.index) },
                                                { separator: true },
                                                { text: "Close other tabs", icon: "edit-clear-all-symbolic", enabled: win.tabList.length > 1, run: () => browser.keepOnly(tab.index) },
                                                { text: "Close tab", icon: "window-close-symbolic", run: () => { if (!browser.closeTab(tab.index)) win.close() } },
                                            ], tab, mouse.x, mouse.y)
                                        } else {
                                            browser.switchTab(tab.index)
                                        }
                                    }
                                }
                                Accessible.role: Accessible.PageTab
                                Accessible.name: modelData.name
                            }
                        }
                        AbstractButton {
                            id: addTab
                            width: 30
                            height: 30
                            anchors.verticalCenter: parent.verticalCenter
                            contentItem: IconImage {
                                name: "list-add-symbolic"
                                sourceSize: Qt.size(16, 16)
                                color: look.text
                            }
                            background: Rectangle { radius: 15; color: addTab.hovered ? look.alpha(look.accent, 0.16) : "transparent" }
                            onClicked: browser.newTab(win.sideInfo.places && win.sideInfo.places.length ? win.sideInfo.places[0].path : "")
                            ToolTip.visible: hovered
                            ToolTip.delay: 600
                            ToolTip.text: win.tr("New tab (Ctrl+T)")
                            Accessible.name: win.tr("New tab")
                        }
                        AbstractButton {
                            id: splitViewButton
                            width: 30
                            height: 30
                            anchors.verticalCenter: parent.verticalCenter
                            contentItem: IconImage {
                                name: "view-dual-symbolic"
                                sourceSize: Qt.size(16, 16)
                                color: win.splitView ? look.accent : look.text
                            }
                            background: Rectangle { radius: 15; color: splitViewButton.hovered ? look.alpha(look.accent, 0.16) : "transparent" }
                            onClicked: win.toggleSplitView()
                            ToolTip.visible: hovered
                            ToolTip.delay: 600
                            ToolTip.text: win.tr("Toggle split view") + " (F3)"
                            Accessible.name: win.tr("Toggle split view")
                        }
                    }
                }
            }

            // ---- Toolbar: Back, Forward, Up, Refresh, where we are, and Empty Trash in the Trash.
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 44
                color: "transparent"
                Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: look.alpha(look.border, 0.8) }
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 2
                    NavButton { icon.name: "go-previous-symbolic"; tip: win.tr("Back") + " (Alt+Left)"; enabled: !!win.placeInfo.back; onClicked: browser.back() }
                    NavButton { icon.name: "go-next-symbolic"; tip: win.tr("Forward") + " (Alt+Right)"; enabled: !!win.placeInfo.forward; onClicked: browser.forward() }
                    NavButton { icon.name: "go-up-symbolic"; tip: win.tr("Up") + " (Alt+Up)"; enabled: !!win.placeInfo.up; onClicked: browser.up() }
                    NavButton { icon.name: "view-refresh-symbolic"; tip: win.tr("Refresh") + " (F5)"; onClicked: win.run("refresh", [], "") }
                    NavButton { visible: win.splitView; icon.name: "edit-copy-symbolic"; tip: win.tr("Copy selection to other pane"); enabled: win.pickedCount() > 0; onClicked: win.sendToSplit(false) }
                    NavButton { visible: win.splitView; icon.name: "go-next-symbolic"; tip: win.tr("Move selection to other pane"); enabled: win.pickedCount() > 0; onClicked: win.sendToSplit(true) }
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.leftMargin: 6
                        implicitHeight: 32
                        radius: 10
                        color: look.alpha(look.raised, 0.6)
                        border.width: 1
                        border.color: look.alpha(look.border, 0.8)
                        clip: true
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 6
                            anchors.rightMargin: 6
                            spacing: 2
                            AbstractButton {
                                visible: !win.editingPath
                                Layout.preferredWidth: 26
                                Layout.preferredHeight: 26
                                contentItem: IconImage {
                                    name: "document-edit-symbolic"
                                    sourceSize: Qt.size(15, 15)
                                    color: editPathButton.hovered ? look.accent : look.dim
                                }
                                background: Rectangle {
                                    radius: 7
                                    color: editPathButton.hovered ? look.alpha(look.accent, 0.15) : "transparent"
                                }
                                onClicked: {
                                    locationEditor.text = win.placeInfo.path || ""
                                    win.editingPath = true
                                    locationEditor.forceActiveFocus()
                                    locationEditor.selectAll()
                                }
                                ToolTip.visible: hovered
                                ToolTip.delay: 600
                                ToolTip.text: win.tr("Edit location") + " (Ctrl+L)"
                                Accessible.name: win.tr("Edit location")
                                id: editPathButton
                            }
                            TextField {
                                id: locationEditor
                                visible: win.editingPath
                                Layout.fillWidth: true
                                text: win.placeInfo.path || ""
                                color: look.text
                                placeholderText: win.tr("Type a path")
                                selectByMouse: true
                                background: Rectangle { color: "transparent" }
                                onAccepted: {
                                    const target = text.trim()
                                    if (target.length > 0)
                                        browser.go(target)
                                    win.editingPath = false
                                    grid.forceActiveFocus()
                                }
                                Keys.onEscapePressed: { win.editingPath = false; grid.forceActiveFocus() }
                            }
                    Repeater {
                        visible: !win.editingPath
                        model: win.placeInfo.crumbs || []
                        delegate: RowLayout {
                            id: crumb
                            required property var modelData
                            required property int index
                            spacing: 2
                            Text {
                                visible: crumb.index > 0
                                text: "›"
                                color: look.dim
                                font.pixelSize: Math.round(13 * look.textScale)
                            }
                            AbstractButton {
                                id: crumbButton
                                implicitHeight: 26
                                implicitWidth: crumbText.implicitWidth + 14
                                enabled: crumb.modelData.path !== ""
                                contentItem: Text {
                                    id: crumbText
                                    text: crumb.modelData.name
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    horizontalAlignment: Text.AlignHCenter
                                    verticalAlignment: Text.AlignVCenter
                                    elide: Text.ElideMiddle
                                }
                                background: Rectangle { radius: 8; color: crumbButton.hovered ? look.alpha(look.raised, 0.9) : "transparent" }
                                onClicked: browser.go(crumb.modelData.path)
                                TapHandler {
                                    acceptedButtons: Qt.RightButton
                                    onTapped: (point, button) => menu.show([
                                        { text: "Open in new tab", icon: "tab-new-symbolic", run: () => browser.newTab(crumb.modelData.path) },
                                        { text: "Copy path", icon: "edit-copy-symbolic", run: () => win.copyText(crumb.modelData.path) },
                                    ], crumbButton, point.position.x, point.position.y)
                                }
                            }
                        }
                    }
                            Item { Layout.fillWidth: true }
                        }
                    }
                    StoreButton {
                        visible: win.placeInfo.kind !== "trash"
                        Layout.leftMargin: 4
                        shell: look
                        text: win.tr("Preferences")
                        onClicked: filesPrefs.open()
                    }
                    StoreButton {
                        visible: win.placeInfo.kind === "trash"
                        Layout.leftMargin: 6
                        shell: look
                        danger: true
                        text: win.tr("Empty Trash")
                        enabled: win.itemList.length > 0
                        onClicked: {
                            const entry = JSON.parse(browser.backgroundMenu()).find(e => e.action === "empty_trash")
                            if (entry)
                                win.doAction(entry, [], "")
                        }
                    }
                }
            }

            RowLayout {
                id: mainContentRow
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // ---- Sidebar
                FilesSidebar {
                    id: sidebar
                    visible: win.roomForSidebar
                    Layout.fillHeight: true
                    Layout.preferredWidth: browser.filesSidebarWidth
                    shell: look
                    files: browser
                    info: win.sideInfo
                    place: win.placeInfo
                    showPlaces: browser.filesShowPlaces
                    showFavorites: browser.filesShowFavorites
                    showNetwork: browser.filesShowNetwork
                    showDrives: browser.filesShowDrives
                    onDropped: (drop, kind, value) => kind === "trash" ? win.dropInTrash(drop) : win.dropOn(drop, value)
                    onUnlockRequested: object => win.unlockDrive(object)
                    onVaultsRequested: vaultDialog.show([])
                    onPlaceMenu: (kind, value, item, x, y) => {
                        const paths = value !== "" && kind !== "encrypted" ? [value] : []
                        win.showMenu(browser.placeMenu(kind, value), paths, value, item, x, y)
                    }
                    Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: look.alpha(look.border, 0.8) }
                }

                // ---- The files
                ColumnLayout {
                    Layout.fillWidth: !win.splitView
                    Layout.fillHeight: true
                    Layout.minimumWidth: win.splitView ? 170 : 0
                    Layout.preferredWidth: win.splitView
                        ? Math.max(170, (mainContentRow.width - (sidebar.visible ? browser.filesSidebarWidth : 0)) / 2)
                        : -1
                    spacing: 0

                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true

                        // Behind the tiles: clicks and drags on empty space.
                        MouseArea {
                            id: space
                            anchors.fill: parent
                            visible: win.placeInfo.kind !== "network"
                            acceptedButtons: Qt.LeftButton | Qt.RightButton
                            property point start
                            property point pointer
                            property bool dragging: false
                            property var before: ({})
                            onPressed: mouse => {
                                grid.forceActiveFocus()
                                win.splitRightActive = false
                                start = Qt.point(mouse.x, mouse.y)
                                pointer = Qt.point(mouse.x, mouse.y)
                                dragging = false
                                before = (mouse.modifiers & Qt.ControlModifier) ? win.picked : ({})
                            }
                            onPositionChanged: mouse => {
                                pointer = Qt.point(mouse.x, mouse.y)
                                if (!(mouse.buttons & Qt.LeftButton))
                                    return
                                if (!dragging && Math.abs(mouse.x - start.x) + Math.abs(mouse.y - start.y) < 6)
                                    return
                                dragging = true
                                updateBand()
                            }
                            onReleased: mouse => {
                                if (mouse.button === Qt.RightButton) {
                                    win.selectNone()
                                    win.showMenu(browser.backgroundMenu(), [], "", space, mouse.x, mouse.y)
                                } else if (!dragging && !(mouse.modifiers & Qt.ControlModifier)) {
                                    win.selectNone()
                                }
                                dragging = false
                            }

                            function updateBand() {
                                band.x = Math.min(start.x, pointer.x)
                                band.y = Math.min(start.y, pointer.y)
                                band.width = Math.abs(pointer.x - start.x)
                                band.height = Math.abs(pointer.y - start.y)
                                win.pickInBand(band, before)
                            }
                        }

                        // Keep extending a marquee selection while the held pointer reaches the
                        // viewport edge. The grid itself is deliberately non-interactive so the
                        // tile drag/drop handlers remain in control of file drags.
                        Timer {
                            interval: 24
                            repeat: true
                            running: space.dragging
                            onTriggered: {
                                const y = grid.mapFromItem(space, 0, space.pointer.y).y
                                const edge = 56
                                let delta = 0
                                if (y < edge)
                                    delta = -Math.ceil((edge - y) / edge * 18)
                                else if (y > grid.height - edge)
                                    delta = Math.ceil((y - (grid.height - edge)) / edge * 18)
                                if (delta !== 0) {
                                    const maxY = Math.max(0, grid.contentHeight - grid.height)
                                    const nextY = Math.max(0, Math.min(maxY, grid.contentY + delta))
                                    if (nextY !== grid.contentY) {
                                        grid.contentY = nextY
                                        space.updateBand()
                                    }
                                }
                            }
                        }

                        // Dropped on empty space: into the folder on screen.
                        DropArea {
                            id: emptyDrop
                            property bool copyAction: false
                            anchors.fill: parent
                            enabled: win.placeInfo.kind === "folder"
                            keys: ["text/uri-list"]
                            onEntered: drag => copyAction = drag.proposedAction === Qt.CopyAction
                            onPositionChanged: drag => copyAction = drag.proposedAction === Qt.CopyAction
                            onDropped: drop => win.dropOn(drop, win.placeInfo.path)
                            Rectangle {
                                anchors.horizontalCenter: parent.horizontalCenter
                                anchors.bottom: parent.bottom
                                anchors.bottomMargin: 14
                                visible: emptyDrop.containsDrag
                                radius: 9
                                color: look.alpha(look.bg, 0.94)
                                border.color: look.alpha(look.accent, 0.6)
                                implicitWidth: emptyDropHint.implicitWidth + 16
                                implicitHeight: emptyDropHint.implicitHeight + 14
                                Text {
                                    id: emptyDropHint
                                    anchors.centerIn: parent
                                    text: emptyDrop.copyAction ? win.tr("Copy into this folder") : win.tr("Move into this folder")
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    font.weight: Font.DemiBold
                                }
                            }
                        }

                        GridView {
                            id: grid
                            anchors.fill: parent
                            anchors.margins: 10
                            anchors.topMargin: browser.filesViewMode === "list" ? 42 : 10
                            visible: win.placeInfo.kind !== "network" && win.itemList.length > 0
                            // The mouse is handled by the tiles and the area behind; the wheel still scrolls.
                            interactive: false
                            clip: true
                            focus: true
                            cellWidth: browser.filesViewMode === "grid" ? browser.filesIconSize + 36 : width
                            cellHeight: browser.filesViewMode === "grid" ? browser.filesIconSize + 68 : browser.filesViewMode === "compact" ? 38 : win.recursiveSearchActive ? 72 : 54
                            model: win.itemList
                            keyNavigationEnabled: false
                            highlightFollowsCurrentItem: false
                            readonly property int columns: Math.max(1, Math.floor(width / cellWidth))
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                            // A WheelHandler takes only mouse wheels unless told otherwise; two-finger
                            // touchpad scrolling comes from a TouchPad device and moves by its exact
                            // pixels. Mouse wheels keep moving by notches (Qt gives them small pixel
                            // steps too, which would make a wheel crawl).
                            WheelHandler {
                                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                                onWheel: event => {
                                    const touchpad = event.device && event.device.type === PointerDevice.TouchPad
                                    const step = touchpad && event.pixelDelta.y !== 0 ? event.pixelDelta.y : event.angleDelta.y
                                    grid.contentY = Math.max(0, Math.min(grid.contentHeight - grid.height,
                                        grid.contentY - step))
                                }
                            }

                            delegate: Item {
                                id: tile
                                required property var modelData
                                required property int index
                                readonly property bool chosen: !!win.picked[modelData.path]
                                readonly property bool previewsEnabled: browser.filesThumbnails && (modelData.dir
                                    ? browser.filesPreviewFolders
                                    : modelData.video ? browser.filesPreviewVideos : browser.filesPreviewImages)
                                property var grab: null
                                width: grid.cellWidth
                                height: grid.cellHeight

                                // Dragging a tile carries it (and the rest of the selection) as file:// links.
                                Item { id: dragGhost }
                                Drag.active: tileArea.drag.active
                                Drag.dragType: Drag.Automatic
                                Drag.supportedActions: Qt.MoveAction | Qt.CopyAction
                                Drag.proposedAction: Qt.MoveAction
                                Drag.mimeData: ({ "text/uri-list": win.urlsFor(tile).join("\r\n") })
                                Drag.onDragFinished: dragGhost.x = dragGhost.y = 0
                                // The picture that follows the pointer: the tile itself, held by its middle.
                                // Half size among icons, where a whole tile would hide the folder under it
                                // and its "Move here".
                                readonly property real dragScale: browser.filesViewMode === "grid" ? 0.5 : 1
                                Drag.hotSpot.x: width * dragScale / 2
                                Drag.hotSpot.y: height * dragScale / 2

                                DropArea {
                                    id: tileDrop
                                    // Above the tile's own picture and name, which are written after it.
                                    z: 2
                                    property bool copyAction: false
                                    anchors.fill: parent
                                    enabled: tile.modelData.dir && win.placeInfo.kind !== "trash"
                                    keys: ["text/uri-list"]
                                    onEntered: drag => copyAction = drag.proposedAction === Qt.CopyAction
                                    onPositionChanged: drag => copyAction = drag.proposedAction === Qt.CopyAction
                                    onDropped: drop => win.dropOn(drop, tile.modelData.path)
                                    Rectangle {
                                        anchors.top: parent.top
                                        anchors.right: parent.right
                                        anchors.topMargin: 5
                                        anchors.rightMargin: 5
                                        visible: tileDrop.containsDrag
                                        radius: 7
                                        color: look.alpha(look.bg, 0.98)
                                        border.color: look.alpha(look.accent, 0.7)
                                        implicitWidth: tileDropHint.implicitWidth + 12
                                        implicitHeight: tileDropHint.implicitHeight + 8
                                        Text {
                                            id: tileDropHint
                                            anchors.centerIn: parent
                                            text: tileDrop.copyAction ? win.tr("Copy here") : win.tr("Move here")
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(11 * look.textScale)
                                            font.weight: Font.DemiBold
                                        }
                                    }
                                }

                                Rectangle {
                                    anchors.fill: parent
                                    anchors.margins: 3
                                    radius: 14
                                    color: tileDrop.containsDrag ? look.alpha(look.accent, 0.35) : tile.chosen ? look.alpha(look.accent, 0.24) : tileArea.containsMouse ? look.alpha(look.raised, 0.7) : "transparent"
                                    border.width: grid.activeFocus && grid.currentIndex === tile.index ? 1 : 0
                                    border.color: look.alpha(look.accent, 0.7)
                                }
                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.margins: 8
                                    spacing: 3
                                    visible: browser.filesViewMode === "grid"
                                    FilesPreview {
                                        Layout.alignment: Qt.AlignHCenter
                                        shell: look
                                        browser: win.filesModel
                                        item: tile.modelData
                                        size: browser.filesIconSize
                                        thumbnailsEnabled: tile.previewsEnabled
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        Layout.topMargin: 2
                                        text: tile.modelData.name
                                        color: look.text
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12 * look.textScale)
                                        horizontalAlignment: Text.AlignHCenter
                                        wrapMode: Text.WrapAnywhere
                                        maximumLineCount: 2
                                        elide: Text.ElideMiddle
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: tile.modelData.kind
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(11 * look.textScale)
                                        horizontalAlignment: Text.AlignHCenter
                                        elide: Text.ElideRight
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        visible: tile.modelData.content_match === true
                                        text: win.tr("Matched in contents")
                                        color: look.accent
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(10 * look.textScale)
                                        horizontalAlignment: Text.AlignHCenter
                                    }
                                    Item { Layout.fillHeight: true }
                                }
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 14
                                    spacing: 12
                                    visible: browser.filesViewMode !== "grid"
                                    FilesPreview {
                                        Layout.preferredWidth: browser.filesViewMode === "compact" ? 24 : 40
                                        Layout.preferredHeight: browser.filesViewMode === "compact" ? 24 : 40
                                        shell: look
                                        browser: win.filesModel
                                        item: tile.modelData
                                        size: browser.filesViewMode === "compact" ? 24 : 40
                                        thumbnailsEnabled: tile.previewsEnabled
                                    }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 0
                                        Text {
                                            Layout.fillWidth: true
                                            text: tile.modelData.name
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(13 * look.textScale)
                                            elide: Text.ElideMiddle
                                        }
                                        Text {
                                            visible: browser.filesViewMode === "list"
                                            Layout.fillWidth: true
                                            text: tile.modelData.kind
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(11 * look.textScale)
                                            elide: Text.ElideRight
                                        }
                                        Text {
                                            visible: win.recursiveSearchActive && browser.filesViewMode === "list"
                                            Layout.fillWidth: true
                                            text: tile.modelData.parent
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(10 * look.textScale)
                                            elide: Text.ElideMiddle
                                        }
                                        Text {
                                            visible: tile.modelData.content_match === true
                                            Layout.fillWidth: true
                                            text: win.tr("Matched in contents")
                                            color: look.accent
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(10 * look.textScale)
                                            elide: Text.ElideRight
                                        }
                                    }
                                    Text {
                                        visible: browser.filesViewMode === "list" && browser.filesShowSize && grid.width >= 520
                                        Layout.preferredWidth: 90
                                        text: tile.modelData.size
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(11 * look.textScale)
                                        horizontalAlignment: Text.AlignRight
                                        elide: Text.ElideLeft
                                    }
                                    Text {
                                        visible: browser.filesViewMode === "list" && browser.filesShowModified && grid.width >= 720
                                        Layout.preferredWidth: 150
                                        text: tile.modelData.modified
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(11 * look.textScale)
                                        horizontalAlignment: Text.AlignRight
                                        elide: Text.ElideLeft
                                    }
                                    Text {
                                        visible: browser.filesViewMode === "list" && browser.filesShowPermissions && grid.width >= 900
                                        Layout.preferredWidth: 130
                                        text: tile.modelData.permissions
                                        color: look.dim
                                        font.family: "monospace"
                                        font.pixelSize: Math.round(10 * look.textScale)
                                        horizontalAlignment: Text.AlignRight
                                        elide: Text.ElideLeft
                                    }
                                }
                                MouseArea {
                                    id: tileArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                                    drag.target: win.placeInfo.kind === "folder" ? dragGhost : null
                                    drag.threshold: 10
                                    onPressed: mouse => {
                                        grid.forceActiveFocus()
                                        win.splitRightActive = false
                                        // Taken now, so it is ready before the drag starts.
                                        if (mouse.button === Qt.LeftButton && drag.target)
                                            tile.grabToImage(result => {
                                                // Kept: the picture behind the url goes with it.
                                                tile.grab = result
                                                tile.Drag.imageSource = result.url
                                            }, Qt.size(tile.width * tile.dragScale, tile.height * tile.dragScale))
                                    }
                                    onClicked: mouse => {
                                        if (mouse.button === Qt.RightButton) {
                                            // Right-clicking something outside the selection moves the selection to it.
                                            if (!tile.chosen)
                                                win.selectOnly(tile.index)
                                            win.openItemMenu(tile, mouse.x, mouse.y)
                                        } else if (mouse.modifiers & Qt.ControlModifier) {
                                            win.toggle(tile.index)
                                        } else if (mouse.modifiers & Qt.ShiftModifier) {
                                            win.selectRange(tile.index)
                                        } else {
                                            win.selectOnly(tile.index)
                                            if (browser.filesSingleClick)
                                                browser.open(tile.modelData.path)
                                        }
                                    }
                                    onDoubleClicked: mouse => {
                                        if (mouse.button === Qt.LeftButton && !browser.filesSingleClick)
                                            browser.open(tile.modelData.path)
                                    }
                                }
                                    ToolTip.visible: browser.filesShowTooltips && tileArea.containsMouse
                                ToolTip.delay: 900
                                ToolTip.text: modelData.name
                                Accessible.role: Accessible.ListItem
                                Accessible.name: modelData.name
                                Accessible.selected: chosen
                            }

                            Keys.onPressed: event => win.gridKey(event)
                        }

                        Rectangle {
                            visible: browser.filesViewMode === "list" && win.placeInfo.kind !== "network"
                            anchors.top: parent.top
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.topMargin: 8
                            anchors.leftMargin: 10
                            anchors.rightMargin: 18
                            height: 28
                            color: "transparent"
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 50
                                spacing: 12
                                Item { Layout.fillWidth: true }
                                Text {
                                    visible: browser.filesShowSize && grid.width >= 520
                                    Layout.preferredWidth: 90
                                    text: win.tr("Size")
                                    color: look.dim
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(11 * look.textScale)
                                    horizontalAlignment: Text.AlignRight
                                }
                                Text {
                                    visible: browser.filesShowModified && grid.width >= 720
                                    Layout.preferredWidth: 150
                                    text: win.tr("Modified")
                                    color: look.dim
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(11 * look.textScale)
                                    horizontalAlignment: Text.AlignRight
                                }
                                Text {
                                    visible: browser.filesShowPermissions && grid.width >= 900
                                    Layout.preferredWidth: 130
                                    text: win.tr("Permissions")
                                    color: look.dim
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(11 * look.textScale)
                                    horizontalAlignment: Text.AlignRight
                                }
                            }
                        }

                        Rectangle {
                            id: band
                            visible: space.dragging
                            color: look.alpha(look.accent, 0.15)
                            border.width: 1
                            border.color: look.accent
                            radius: 4
                        }

                        Text {
                            anchors.centerIn: parent
                            width: Math.min(parent.width - 40, 520)
                            visible: win.placeInfo.kind !== "network" && win.itemList.length === 0 && !browser.loading
                            text: browser.emptyText
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(15 * look.textScale)
                            horizontalAlignment: Text.AlignHCenter
                            wrapMode: Text.WordWrap
                        }

                        FilesNetwork {
                            id: network
                            anchors.fill: parent
                            visible: win.placeInfo.kind === "network"
                            shell: look
                            files: browser
                            info: win.netInfo
                            onServerMenu: (address, item, x, y) => win.showMenu(browser.placeMenu("server", address), [], address, item, x, y)
                        }

                        // A place still being read (another computer can take a while): what is
                        // shown is the folder before, so it is dimmed and takes no clicks.
                        Item {
                            id: loadingCover
                            anchors.fill: parent
                            property bool shown: false
                            visible: shown && browser.loading
                            Timer {
                                interval: 180
                                running: browser.loading
                                onTriggered: loadingCover.shown = true
                            }
                            Connections {
                                target: browser
                                function onLoadingChanged() {
                                    if (!browser.loading)
                                        loadingCover.shown = false
                                }
                            }
                            Rectangle {
                                anchors.fill: parent
                                color: look.alpha(look.bg, 0.72)
                            }
                            MouseArea {
                                anchors.fill: parent
                                acceptedButtons: Qt.AllButtons
                                hoverEnabled: true
                                onWheel: wheel => wheel.accepted = true
                            }
                            Column {
                                anchors.centerIn: parent
                                spacing: 12
                                BusyIndicator {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    running: loadingCover.visible
                                    implicitWidth: 40
                                    implicitHeight: 40
                                }
                                Text {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    text: win.tr("Loading…")
                                    color: look.dim
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(14 * look.textScale)
                                }
                            }
                        }
                    }

                    // ---- Status bar: where we are, and what is going on.
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: 38
                        color: "transparent"
                        Rectangle { width: parent.width; height: 1; color: look.alpha(look.border, 0.8) }
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 14
                            spacing: 2
                            Text {
                                id: statusText
                                Layout.fillWidth: true
                                text: browser.transferRunning
                                    ? browser.transferProgress + (browser.transferQueueCount > 0
                                        ? " · " + browser.transferQueueCount + " " + win.tr("queued") : "")
                                    : browser.loading && win.recursiveSearchActive
                                        ? win.tr("Searching") + " · " + win.searchProgressValue + " " + win.tr("items scanned")
                                        : browser.status
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                                horizontalAlignment: Text.AlignRight
                                elide: Text.ElideRight
                                onTextChanged: {
                                    win.pendingStatusAnnouncement = statusText.text
                                    if (statusText.text.trim() !== "" && !accessibleStatusTimer.running)
                                        accessibleStatusTimer.start()
                                }
                            }
                            StoreButton {
                                visible: browser.connectionRunning
                                shell: look
                                danger: true
                                text: win.tr("Cancel")
                                onClicked: browser.cancelConnection()
                            }
                            StoreButton {
                                visible: browser.transferRunning && !String(browser.transferProgress).startsWith(win.tr("Checking for name conflicts"))
                                shell: look
                                danger: true
                                text: win.tr("Cancel")
                                onClicked: browser.cancelTransfer()
                            }
                            StoreButton {
                                visible: browser.transferQueueCount > 0
                                shell: look
                                text: win.tr("Clear queue")
                                onClicked: browser.clearTransferQueue()
                            }
                            StoreButton {
                                visible: browser.loading && win.recursiveSearchActive && !browser.transferRunning
                                shell: look
                                text: win.tr("Cancel search")
                                onClicked: sidebar.searchField.text = ""
                            }
                            StoreButton {
                                visible: browser.canUndo && !browser.transferRunning
                                shell: look
                                text: win.tr("Undo")
                                onClicked: browser.undo()
                            }
                        }
                    }
                }

                // ---- Details (not in split view: the two panes share the width)
                Rectangle {
                    visible: win.roomForDetails && !win.splitView
                    Layout.fillHeight: true
                    Layout.preferredWidth: browser.filesDetailsWidth
                    color: "transparent"
                    Rectangle { width: 1; height: parent.height; color: look.alpha(look.border, 0.8) }
                    FilesDetails {
                        anchors.fill: parent
                        anchors.leftMargin: 1
                        shell: look
                        browser: win.filesModel
                        info: win.detailInfo
                    }
                }

                FilesSplitPane {
                    visible: win.splitView
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumWidth: 170
                    shell: look
                    files: splitBrowser
                    otherFiles: browser
                    onFocusRequested: win.splitRightActive = true
                }
            }
        }
    }

    // Select what the dragged box touches (plus what was selected before, with Ctrl).
    function pickInBand(rect, before) {
        const top = rect.y - grid.y + grid.contentY
        const left = rect.x - grid.x
        const next = Object.assign({}, before)
        for (let i = 0; i < itemList.length; i++) {
            const x = (i % grid.columns) * grid.cellWidth
            const y = Math.floor(i / grid.columns) * grid.cellHeight
            if (x < left + rect.width && x + grid.cellWidth > left && y < top + rect.height && y + grid.cellHeight > top)
                next[itemList[i].path] = true
        }
        picked = next
    }

    // Keys on the grid: moving, selecting and the file actions.
    function gridKey(event) {
        const ctrl = event.modifiers & Qt.ControlModifier
        const shift = event.modifiers & Qt.ShiftModifier
        const count = itemList.length
        if (event.key === Qt.Key_Backspace && !ctrl && !shift) {
            browser.back()
            event.accepted = true
            return
        }
        let move = 0
        switch (event.key) {
        case Qt.Key_Left: move = -1; break
        case Qt.Key_Right: move = 1; break
        case Qt.Key_Up: move = -grid.columns; break
        case Qt.Key_Down: move = grid.columns; break
        case Qt.Key_Home: move = -count; break
        case Qt.Key_End: move = count; break
        }
        if (move !== 0 && !(event.modifiers & Qt.AltModifier)) {
            if (count === 0)
                return
            const from = grid.currentIndex < 0 ? (move > 0 ? -1 : count) : grid.currentIndex
            const to = Math.max(0, Math.min(count - 1, from + move))
            if (shift)
                selectRange(to)
            else
                selectOnly(to)
            grid.positionViewAtIndex(to, GridView.Contain)
            event.accepted = true
            return
        }
        event.accepted = true
        if (ctrl && event.key === Qt.Key_C) run("copy", pickedPaths(), "")
        else if (ctrl && event.key === Qt.Key_X) run("cut", pickedPaths(), "")
        else if (ctrl && event.key === Qt.Key_V) run("paste", [], "")
        else if (ctrl && event.key === Qt.Key_A) selectAll()
        else if (ctrl && shift && event.key === Qt.Key_N) doAction(JSON.parse(browser.backgroundMenu()).find(e => e.action === "new_folder") || {}, [], "")
        else if (event.key === Qt.Key_F2) key("rename")
        else if (event.key === Qt.Key_Delete && (shift || placeInfo.kind === "trash")) key("delete")
        else if (event.key === Qt.Key_Delete) run("trash", pickedPaths(), "")
        else if (event.key === Qt.Key_Escape) selectNone()
        else if (event.key === Qt.Key_Space && !ctrl) run("quicklook", pickedPaths(), "")
        else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
            const paths = pickedPaths()
            if (paths.length === 1)
                browser.open(paths[0])
        } else if (event.key === Qt.Key_Menu || (shift && event.key === Qt.Key_F10)) {
            const at = grid.currentIndex >= 0 && grid.itemAtIndex(grid.currentIndex)
            openItemMenu(at || grid, 40, 40)
        } else event.accepted = false
    }

    // ---- Dialogs

    FilesVaults {
        id: vaultDialog
        shell: look
        transfersRunning: win.anyTransferRunning || win.anyTransferQueued
        onOpenFolder: path => browser.go(path)
        onMoveFiles: (paths, destination) => win.run("drop", paths, JSON.stringify({to: destination, copy: false}))
        onVaultsChanged: { browser.checkVaults(); splitBrowser.checkVaults() }
    }

    Dialog {
        id: filesPrefs
        width: Math.min(820, parent ? parent.width - 40 : 820)
        height: Math.min(590, parent ? parent.height - 40 : 590)
        property int page: 0
        property var pageNames: [win.tr("General"), win.tr("Startup"), win.tr("View Modes"), win.tr("Navigation"),
                                 win.tr("Previews"), win.tr("Panels"), win.tr("Sidebar"), win.tr("Confirmations"),
                                 win.tr("Trash"), win.tr("Services")]
        contentItem: RowLayout {
            spacing: 0
            Rectangle {
                Layout.fillHeight: true
                Layout.preferredWidth: 176
                color: look.alpha(look.raised, 0.38)
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 4
                    Title { text: win.tr("Configure Yggdrasil") }
                    // Scrolls, so all ten sections stay reachable in a small window.
                    ListView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        spacing: 4
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                        model: filesPrefs.pageNames
                        delegate: AbstractButton {
                            id: prefTab
                            required property string modelData
                            required property int index
                            width: ListView.view ? ListView.view.width : 156
                            implicitHeight: 38
                            text: modelData
                            leftPadding: 12
                            onClicked: filesPrefs.page = index
                            contentItem: Text {
                                text: prefTab.text
                                color: filesPrefs.page === prefTab.index ? look.text : look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                                font.weight: filesPrefs.page === prefTab.index ? Font.DemiBold : Font.Normal
                                verticalAlignment: Text.AlignVCenter
                                elide: Text.ElideRight
                            }
                            background: Rectangle {
                                radius: 9
                                color: filesPrefs.page === prefTab.index ? look.alpha(look.accent, 0.2)
                                    : prefTab.hovered ? look.alpha(look.raised, 0.75) : "transparent"
                            }
                        }
                    }
                }
            }
            Rectangle { Layout.fillHeight: true; Layout.preferredWidth: 1; color: look.alpha(look.border, 0.8) }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.margins: 18
                spacing: 10
                Title { text: filesPrefs.pageNames[filesPrefs.page] }
                Words { text: win.tr("Changes are saved immediately and apply to Yggdrasil.") }
                Flickable {
                    id: prefsScroll
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    contentWidth: width
                    contentHeight: pageStack.implicitHeight
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                    StackLayout {
                        id: pageStack
                        width: prefsScroll.width
                        currentIndex: filesPrefs.page

                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Open items with a single click"); checked: browser.filesSingleClick; onToggled: browser.setPreference("single_click", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show file name tooltips"); checked: browser.filesShowTooltips; onToggled: browser.setPreference("show_tooltips", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show hidden files"); checked: browser.showHidden; onToggled: browser.setPreference("show_hidden", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Folders first when sorting"); checked: browser.filesFoldersFirst; onToggled: browser.setPreference("folders_first", checked ? "true" : "false") }
                        }
                        ColumnLayout {
                            spacing: 10
                            Words { text: win.tr("Choose the location and tabs shown when Files starts.") }
                            PreferenceSwitch { shell: look; text: win.tr("Start at the last folder"); checked: browser.filesStartLastLocation; onToggled: browser.setPreference("start_last_location", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Restore tabs next time Files opens"); checked: browser.filesRestoreTabs; onToggled: browser.setPreference("restore_tabs", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Open new tabs in Home"); checked: browser.filesNewTabHome; onToggled: browser.setPreference("new_tab_home", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Place new tabs"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("After the current tab"), win.tr("At the end")]; currentIndex: browser.filesNewTabPosition === "after_current" ? 0 : 1; onActivated: index => browser.setPreference("new_tab_position", index === 0 ? "after_current" : "end") }
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("When closing Split View, keep"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("Left pane"), win.tr("Right pane"), win.tr("Active pane")]; currentIndex: ["left", "right", "active"].indexOf(browser.filesSplitClose); onActivated: index => browser.setPreference("split_close", ["left", "right", "active"][index]) }
                            }
                        }
                        ColumnLayout {
                            spacing: 10
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Default view style"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("Icons"), win.tr("Details"), win.tr("Compact")]; currentIndex: ["grid", "list", "compact"].indexOf(browser.filesViewMode); onActivated: index => browser.setPreference("view_mode", ["grid", "list", "compact"][index]) }
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Sort items by"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("Name"), win.tr("Type"), win.tr("Size"), win.tr("Modified")]; currentIndex: ["name", "type", "size", "modified"].indexOf(browser.filesSort); onActivated: index => browser.setPreference("sort", ["name", "type", "size", "modified"][index]) }
                            }
                            PreferenceSwitch { shell: look; text: win.tr("Reverse sort order"); checked: browser.filesSortReverse; onToggled: browser.setPreference("sort_reverse", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Remember display style for each folder"); checked: browser.filesRememberView; onToggled: browser.setPreference("remember_view", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show Size column"); checked: browser.filesShowSize; onToggled: browser.setPreference("show_size", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show Modified column"); checked: browser.filesShowModified; onToggled: browser.setPreference("show_modified", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show Permissions column"); checked: browser.filesShowPermissions; onToggled: browser.setPreference("show_permissions", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Date format"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("Long date"), win.tr("Short date"), win.tr("Relative")]; currentIndex: ["long", "short", "relative"].indexOf(browser.filesDateStyle); onActivated: index => browser.setPreference("date_style", ["long", "short", "relative"][index]) }
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Permissions format"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("Symbolic (rwx)"), win.tr("Octal"), win.tr("Both")]; currentIndex: ["symbolic", "octal", "combined"].indexOf(browser.filesPermissionsStyle); onActivated: index => browser.setPreference("permissions_style", ["symbolic", "octal", "combined"][index]) }
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Default icon size"); Layout.fillWidth: true }
                                Slider { from: 64; to: 160; stepSize: 16; value: browser.filesIconSize; onMoved: browser.setPreference("icon_size", Math.round(value).toString()) }
                            }
                        }
                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Search inside subfolders on local disks"); checked: browser.filesSearchRecursive; onToggled: browser.setPreference("search_recursive", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Limit search results to"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("All files"), win.tr("Folders"), win.tr("Images"), win.tr("Videos"), win.tr("Audio"), win.tr("Documents"), win.tr("Code")]; currentIndex: ["all", "folders", "images", "videos", "audio", "documents", "code"].indexOf(browser.filesSearchKind); onActivated: index => browser.setPreference("search_kind", ["all", "folders", "images", "videos", "audio", "documents", "code"][index]) }
                            }
                            Words { text: win.tr("Search filters are also available beside the search field.") }
                        }
                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Show thumbnails and previews in the file view"); checked: browser.filesThumbnails; onToggled: browser.setPreference("thumbnails", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Preview pictures"); checked: browser.filesPreviewImages; onToggled: browser.setPreference("preview_images", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Preview video frames"); checked: browser.filesPreviewVideos; onToggled: browser.setPreference("preview_videos", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Preview folder contents"); checked: browser.filesPreviewFolders; onToggled: browser.setPreference("preview_folders", checked ? "true" : "false") }
                            StoreButton {
                                shell: look
                                text: win.tr("Clear thumbnail cache")
                                onClicked: confirmAction.show(win.tr("Clear thumbnail cache?"),
                                    win.tr("Cached thumbnails will be removed and created again as needed."),
                                    () => browser.clearThumbnailCache(), win.tr("Clear cache"), false)
                            }
                            Words { text: win.tr("Allowed preview MIME types (comma separated)") }
                            PreferenceField {
                                Layout.fillWidth: true
                                text: browser.filesPreviewMimes
                                selectByMouse: true
                                placeholderText: "image/*, video/*"
                                onAccepted: browser.setPreference("preview_mimes", text)
                                onEditingFinished: browser.setPreference("preview_mimes", text)
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Maximum local preview file size (MiB)"); Layout.fillWidth: true }
                                PreferenceSpin { from: 1; to: 1024; value: browser.filesPreviewMaxLocalMb; editable: true; onValueModified: browser.setPreference("preview_max_local_mb", value.toString()) }
                            }
                            PreferenceSwitch { shell: look; text: win.tr("Allow previews on network drives"); checked: browser.filesPreviewRemote; onToggled: browser.setPreference("preview_remote", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Maximum remote preview file size (MiB)"); Layout.fillWidth: true }
                                PreferenceSpin { from: 1; to: 1024; value: browser.filesPreviewMaxRemoteMb; editable: true; enabled: browser.filesPreviewRemote; onValueModified: browser.setPreference("preview_max_remote_mb", value.toString()) }
                            }
                            Words { text: win.tr("Remote preview limits are checked on a worker thread; network servers may take longer to report file sizes.") }
                            PreferenceSwitch { shell: look; text: win.tr("Allow previews inside encrypted vaults"); checked: browser.filesPreviewVaults; onToggled: browser.setPreference("preview_vaults", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Maximum vault preview file size (MiB)"); Layout.fillWidth: true }
                                PreferenceSpin { from: 1; to: 1024; value: browser.filesPreviewMaxVaultMb; editable: true; enabled: browser.filesPreviewVaults; onValueModified: browser.setPreference("preview_max_vault_mb", value.toString()) }
                            }
                            Words { text: win.tr("Vault video thumbnails stay in temporary memory and are cleared when the vault is locked.") }
                        }
                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Show the details panel"); checked: browser.filesDetailsVisible; onToggled: browser.setPreference("details_visible", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Details panel width"); Layout.fillWidth: true }
                                Slider { from: 180; to: 480; stepSize: 10; value: browser.filesDetailsWidth; onMoved: browser.setPreference("details_width", Math.round(value).toString()) }
                            }
                        }
                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Show the Places sidebar"); checked: browser.filesSidebarVisible; onToggled: browser.setPreference("sidebar_visible", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Sidebar width"); Layout.fillWidth: true }
                                Slider { from: 160; to: 420; stepSize: 10; value: browser.filesSidebarWidth; onMoved: browser.setPreference("sidebar_width", Math.round(value).toString()) }
                            }
                            PreferenceSwitch { shell: look; text: win.tr("Places section"); checked: browser.filesShowPlaces; onToggled: browser.setPreference("show_places", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Favorites section"); checked: browser.filesShowFavorites; onToggled: browser.setPreference("show_favorites", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Network section"); checked: browser.filesShowNetwork; onToggled: browser.setPreference("show_network", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Mounted drives section"); checked: browser.filesShowDrives; onToggled: browser.setPreference("show_drives", checked ? "true" : "false") }
                        }
                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Ask before moving items to Trash"); checked: browser.filesConfirmTrash; onToggled: browser.setPreference("confirm_trash", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Ask before deleting items for good"); checked: browser.filesConfirmDelete; onToggled: browser.setPreference("confirm_delete", checked ? "true" : "false") }
                            Words { text: win.tr("Permanent deletion cannot be undone. Moving items to Trash can be undone from the toolbar.") }
                        }
                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Ask before emptying Trash"); checked: browser.filesConfirmEmptyTrash; onToggled: browser.setPreference("confirm_empty_trash", checked ? "true" : "false") }
                            RowLayout {
                                Layout.fillWidth: true
                                Words { text: win.tr("Automatically remove items older than"); Layout.fillWidth: true }
                                FilesCombo { shell: look; model: [win.tr("Never"), win.tr("7 days"), win.tr("30 days"), win.tr("90 days")]; currentIndex: [0, 7, 30, 90].indexOf(browser.filesTrashRetentionDays); onActivated: index => browser.setPreference("trash_retention_days", [0, 7, 30, 90][index].toString()) }
                            }
                            Words { text: win.tr("Expired items are permanently deleted when Yggdrasil starts or when this limit changes. Emptying Trash removes all items immediately.") }
                        }
                        ColumnLayout {
                            spacing: 10
                            PreferenceSwitch { shell: look; text: win.tr("Show Open Terminal actions in menus"); checked: browser.filesServiceTerminal; onToggled: browser.setPreference("service_terminal", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show archive extract and compress actions"); checked: browser.filesServiceArchives; onToggled: browser.setPreference("service_archives", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show Create Shortcut on Desktop action"); checked: browser.filesServiceShortcut; onToggled: browser.setPreference("service_shortcut", checked ? "true" : "false") }
                            PreferenceSwitch { shell: look; text: win.tr("Show Set as Wallpaper for pictures"); checked: browser.filesServiceWallpaper; onToggled: browser.setPreference("service_wallpaper", checked ? "true" : "false") }
                            Words { text: win.tr("Archive actions appear only when the ValkyrieOS archive app is installed.") }
                        }
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    StoreButton { shell: look; text: win.tr("Reset defaults"); onClicked: browser.resetPreferences() }
                    Item { Layout.fillWidth: true }
                    StoreButton { shell: look; text: win.tr("Close"); onClicked: filesPrefs.close() }
                }
            }
        }
    }

    // Text and number boxes for Preferences, in the theme's colours rather than Qt's plain ones.
    component PreferenceField: TextField {
        color: look.text
        placeholderTextColor: look.dim
        selectionColor: look.alpha(look.accent, 0.4)
        selectedTextColor: look.text
        font.family: "Inter"
        font.pixelSize: Math.round(13 * look.textScale)
        leftPadding: 12
        rightPadding: 12
        background: Rectangle {
            implicitHeight: 38
            radius: 9
            color: look.alpha(look.raised, 0.8)
            border.width: 1
            border.color: parent.activeFocus ? look.accent : look.alpha(look.border, 0.8)
        }
    }
    component PreferenceSpin: SpinBox {
        palette.base: look.alpha(look.raised, 0.8)
        palette.button: look.alpha(look.raised, 0.95)
        palette.mid: look.alpha(look.accent, 0.3)
        palette.text: look.text
        palette.buttonText: look.text
        palette.highlight: look.accent
        palette.highlightedText: look.text
        font.family: "Inter"
    }
    // The Preferences page keeps its existing KDE-style categories and row layout. These two
    // local controls only replace the default Qt styling so its settings match the Nordic shell.
    component PreferenceSwitch: Switch {
        id: preferenceSwitch
        required property var shell
        Layout.fillWidth: true
        implicitHeight: 38
        leftPadding: 0
        rightPadding: 58
        spacing: 10
        font.family: "Inter"
        font.pixelSize: Math.round(13 * shell.textScale)
        contentItem: Text {
            text: preferenceSwitch.text
            color: preferenceSwitch.enabled ? preferenceSwitch.shell.text : preferenceSwitch.shell.dim
            font: preferenceSwitch.font
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.WordWrap
        }
        indicator: Rectangle {
            x: preferenceSwitch.width - width
            y: (preferenceSwitch.height - height) / 2
            width: 44
            height: 24
            radius: 12
            color: preferenceSwitch.checked ? preferenceSwitch.shell.accent
                : preferenceSwitch.shell.alpha(preferenceSwitch.shell.raised, 0.9)
            border.width: preferenceSwitch.activeFocus ? 2 : 1
            border.color: preferenceSwitch.activeFocus ? preferenceSwitch.shell.accent : preferenceSwitch.shell.border
            opacity: preferenceSwitch.enabled ? 1 : 0.5
            Behavior on color { ColorAnimation { duration: 120 } }
            Rectangle {
                x: preferenceSwitch.checked ? parent.width - width - 3 : 3
                anchors.verticalCenter: parent.verticalCenter
                width: 18
                height: 18
                radius: 9
                color: preferenceSwitch.checked ? preferenceSwitch.shell.accentInk : "#ECEFF4"
                Behavior on x { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
            }
        }
        Accessible.name: text
        Accessible.role: Accessible.CheckBox
    }

    component Dialog: Popup {
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(460, parent ? parent.width - 60 : 460)
        modal: true
        focus: true
        padding: 22
        Overlay.modal: Rectangle { color: "#66000000" }
        background: Rectangle {
            radius: 18
            color: look.panel
            border.width: look.contrast ? 2 : 1
            border.color: look.alpha(look.accent, 0.35)
        }
        onClosed: grid.forceActiveFocus()
    }

    component Title: Text {
        Layout.fillWidth: true
        color: look.text
        font.family: "Inter"
        font.pixelSize: Math.round(18 * look.textScale)
        font.weight: Font.Bold
        wrapMode: Text.WordWrap
    }

    component Words: Text {
        Layout.fillWidth: true
        color: look.text
        font.family: "Inter"
        font.pixelSize: Math.round(13 * look.textScale)
        wrapMode: Text.WordWrap
        lineHeight: 1.2
    }

    // A name to type, or "are you sure".
    Dialog {
        id: ask
        property var q: ({})
        property var done: null
        function show(question, then) {
            q = question
            done = then
            open()
        }
        function accept() {
            if (q.value !== null && q.value !== undefined && field.text.trim() === "")
                return
            const then = done
            const answer = field.text
            // A password is not left behind in the field.
            field.text = ""
            close()
            if (then)
                then(answer)
        }
        onAboutToShow: {
            field.echoMode = q.secret ? TextInput.Password : TextInput.Normal
            field.text = q.value || ""
            Qt.callLater(() => {
                if (field.visible) {
                    field.forceActiveFocus()
                    // The name without its ending, as people mostly change that part.
                    const dot = ask.q.secret ? -1 : field.text.lastIndexOf(".")
                    field.select(0, dot > 0 ? dot : field.text.length)
                } else {
                    okButton.forceActiveFocus()
                }
            })
        }
        contentItem: ColumnLayout {
            spacing: 14
            Title { text: ask.q.title || "" }
            Words { text: ask.q.text || ""; visible: text !== "" }
            // Fingerprints and the like: one per line, letter for letter.
            Text {
                Layout.fillWidth: true
                visible: text !== ""
                text: ask.q.detail || ""
                color: look.text
                font.family: "monospace"
                font.pixelSize: Math.round(11 * look.textScale)
                wrapMode: Text.WrapAnywhere
                lineHeight: 1.3
            }
            SettingsField {
                id: field
                Layout.fillWidth: true
                shell: look
                visible: ask.q.value !== null && ask.q.value !== undefined
                onAccepted: ask.accept()
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 10
                StoreButton { shell: look; text: win.tr("Cancel"); onClicked: ask.close() }
                StoreButton {
                    id: okButton
                    shell: look
                    primary: !ask.q.danger
                    danger: !!ask.q.danger
                    text: ask.q.accept || win.tr("OK")
                    onClicked: ask.accept()
                    Keys.onReturnPressed: ask.accept()
                    activeFocusOnTab: true
                }
            }
        }
    }

    Dialog {
        id: confirmAction
        property string heading: ""
        property string body: ""
        property string acceptLabel: ""
        property bool danger: true
        property var done: null
        property string transferTarget: ""
        property var transferPaths: []
        function chooseTransfer(names, folder, paths) {
            heading = win.tr("Copy or move these items?")
            body = names
            transferTarget = folder
            transferPaths = paths
            open()
        }
        function show(title, message, then, label, isDanger) {
            heading = title
            body = message
            done = then
            acceptLabel = label || win.tr("Move to Trash")
            danger = isDanger !== false
            open()
        }
        function accept() {
            const then = done
            close()
            if (then) then()
        }
        function transfer(copy) {
            const to = transferTarget
            const paths = transferPaths.slice()
            close()
            transferTarget = ""
            transferPaths = []
            win.run("drop", paths, JSON.stringify({ to: to, copy: copy }))
        }
        contentItem: ColumnLayout {
            spacing: 14
            Title { text: confirmAction.heading }
            Words { text: confirmAction.body }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 10
                StoreButton { shell: look; text: win.tr("Cancel"); onClicked: confirmAction.close() }
                StoreButton {
                    visible: confirmAction.transferTarget !== ""
                    shell: look
                    text: win.tr("Move")
                    onClicked: confirmAction.transfer(false)
                }
                StoreButton {
                    visible: confirmAction.transferTarget !== ""
                    shell: look
                    primary: true
                    text: win.tr("Copy")
                    onClicked: confirmAction.transfer(true)
                }
                StoreButton {
                    visible: confirmAction.transferTarget === ""
                    shell: look
                    danger: confirmAction.danger
                    text: confirmAction.acceptLabel
                    onClicked: confirmAction.accept()
                }
            }
        }
    }

    // Something went wrong.
    Dialog {
        id: closeDuringTransfer
        contentItem: ColumnLayout {
            spacing: 14
            Title { text: win.tr("File work is still in progress") }
            Words { text: win.tr("Wait for it to finish, or cancel it and close after partial files are cleaned up. Items already completed will stay in place.") + " " + win.tr("Queued transfers are cleared if you cancel and close.") }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 10
                StoreButton { shell: look; text: win.tr("Keep window open"); onClicked: closeDuringTransfer.close() }
                StoreButton {
                    shell: look
                    danger: true
                    text: win.tr("Cancel transfer and close")
                    onClicked: {
                        closeDuringTransfer.close()
                        browser.clearTransferQueue()
                        splitBrowser.clearTransferQueue()
                        if (browser.transferConflicts !== "") browser.resolveTransferConflict("cancel")
                        if (splitBrowser.transferConflicts !== "") splitBrowser.resolveTransferConflict("cancel")
                        if (win.anyTransferRunning) {
                            win.closeAfterTransfer = true
                            browser.cancelTransfer()
                            splitBrowser.cancelTransfer()
                        } else {
                            win.close()
                        }
                    }
                }
            }
        }
    }

    Dialog {
        id: transferConflictDialog
        modal: true
        closePolicy: Popup.NoAutoClose
        width: Math.min(500, win.width - 36)
        contentItem: ColumnLayout {
            spacing: 14
            Title { text: win.tr("Files with these names already exist") }
            Words {
                text: {
                    const count = win.conflictInfo.count || 0
                    const names = win.conflictInfo.names || []
                    let detail = count === 1 ? win.tr("One item conflicts with an existing name.")
                        : win.tr("%1 items conflict with existing names.").arg(count)
                    if (names.length)
                        detail += "\n" + names.join("\n") + (count > names.length ? "\n…" : "")
                    return detail
                }
            }
            Words { text: win.conflictInfo.canReplace === false
                ? win.tr("Keep both or skip conflicts. Vault items cannot be replaced through the Trash.")
                : win.tr("Choose how to handle every conflict in this transfer. Replaced items go to Trash and can be restored with Undo.") }
            RowLayout {
                Layout.fillWidth: true
                StoreButton { shell: look; text: win.tr("Cancel transfer"); onClicked: win.answerConflict("cancel") }
                Item { Layout.fillWidth: true }
                StoreButton { shell: look; text: win.tr("Keep both"); onClicked: win.answerConflict("keep") }
                StoreButton { shell: look; text: win.tr("Skip conflicts"); onClicked: win.answerConflict("skip") }
                StoreButton { shell: look; danger: true; text: win.tr("Replace"); enabled: win.conflictInfo.canReplace !== false; onClicked: win.answerConflict("replace") }
            }
        }
    }

    Dialog {
        id: message
        readonly property var m: JSON.parse(browser.message || "{}")
        onClosed: browser.message = ""
        onOpened: closeButton.forceActiveFocus()
        contentItem: ColumnLayout {
            spacing: 14
            Title { text: message.m.title || "" }
            Words { text: message.m.text || "" }
            StoreButton {
                id: closeButton
                Layout.alignment: Qt.AlignRight
                shell: look
                primary: true
                text: win.tr("Close")
                onClicked: message.close()
                Keys.onReturnPressed: message.close()
            }
        }
    }

    // Choose which app opens a file, and maybe always.
    Dialog {
        id: openWith
        property var paths: []
        property var apps: []
        height: Math.min(520, parent ? parent.height - 60 : 520)
        function show(chosen) {
            paths = chosen
            apps = JSON.parse(browser.appsFor(JSON.stringify(chosen)))
            appList.currentIndex = 0
            always.checked = false
            open()
            appList.forceActiveFocus()
        }
        function accept() {
            if (appList.currentIndex < 0 || appList.currentIndex >= apps.length)
                return
            browser.openWith(apps[appList.currentIndex].id, JSON.stringify(paths), always.checked)
            close()
        }
        contentItem: ColumnLayout {
            spacing: 12
            Title { text: win.tr("Open with") }
            ListView {
                id: appList
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                model: openWith.apps
                spacing: 2
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                Keys.onReturnPressed: openWith.accept()
                delegate: Rectangle {
                    id: appRow
                    required property var modelData
                    required property int index
                    width: appList.width - 8
                    height: 40
                    radius: 10
                    color: ListView.isCurrentItem ? look.alpha(look.accent, 0.22) : appArea.containsMouse ? look.alpha(look.raised, 0.8) : "transparent"
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        spacing: 10
                        StoreIcon { icon: appRow.modelData.icon; size: 26 }
                        Text {
                            Layout.fillWidth: true
                            text: appRow.modelData.name
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                            elide: Text.ElideRight
                        }
                    }
                    MouseArea {
                        id: appArea
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: appList.currentIndex = appRow.index
                        onDoubleClicked: openWith.accept()
                    }
                }
            }
            CheckBox {
                id: always
                text: win.tr("Always use this for files of this kind")
                contentItem: Text {
                    leftPadding: always.indicator.width + 8
                    text: always.text
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    verticalAlignment: Text.AlignVCenter
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 10
                StoreButton { shell: look; text: win.tr("Cancel"); onClicked: openWith.close() }
                StoreButton { shell: look; primary: true; text: win.tr("Open"); onClicked: openWith.accept() }
            }
        }
    }

    // What a file is, how big it is, and whether it may run.
    Dialog {
        id: properties
        property string path: ""
        property var p: ({})
        readonly property var sized: JSON.parse(browser.sized || "{}")
        function show(target) {
            if (!target)
                return
            path = target
            p = JSON.parse(browser.properties(target))
            open()
        }
        onOpened: propertiesClose.forceActiveFocus()
        component Line: RowLayout {
            property string label: ""
            property string value: ""
            Layout.fillWidth: true
            visible: value !== ""
            spacing: 16
            Text {
                Layout.preferredWidth: 90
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
            Title { text: properties.p.name || ""; elide: Text.ElideMiddle; wrapMode: Text.NoWrap }
            Line { label: win.tr("Kind"); value: properties.p.kind || "" }
            Line { label: win.tr("In"); value: properties.p.folder || "" }
            Line {
                label: win.tr("Size")
                value: properties.sized.path === properties.path ? properties.sized.text : win.tr("Counting…")
            }
            Line { label: win.tr("Changed"); value: properties.p.changed || "" }
            Line { label: win.tr("Link to"); value: properties.p.link || "" }
            CheckBox {
                id: runnable
                visible: !!properties.p.file
                checked: !!properties.p.runnable
                text: win.tr("Allow running this file as a program")
                onToggled: browser.setRunnable(properties.path, checked)
                contentItem: Text {
                    leftPadding: runnable.indicator.width + 8
                    text: runnable.text
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    verticalAlignment: Text.AlignVCenter
                }
            }
            StoreButton {
                id: propertiesClose
                Layout.alignment: Qt.AlignRight
                shell: look
                primary: true
                text: win.tr("Close")
                onClicked: properties.close()
                Keys.onReturnPressed: properties.close()
            }
        }
    }

    ResizeHandles { window: win }

    // A round icon button for the toolbar.
    component NavButton: AbstractButton {
        id: nav
        property string tip: ""
        implicitWidth: 34
        implicitHeight: 34
        icon.width: 18
        icon.height: 18
        opacity: enabled ? 1 : 0.35
        contentItem: IconImage {
            name: nav.icon.name
            sourceSize: Qt.size(18, 18)
            color: look.text
        }
        background: Rectangle { radius: 17; color: nav.hovered && nav.enabled ? look.alpha(look.accent, 0.16) : "transparent" }
        ToolTip.visible: hovered && tip !== ""
        ToolTip.delay: 600
        ToolTip.text: tip
        Accessible.name: tip
    }
}
