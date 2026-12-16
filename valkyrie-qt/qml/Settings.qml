import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Settings. The pages are made in Rust (src/settings/) as a list of items; this draws them and
// sends what the person does back as `act(action, value)`.
Window {
    id: win

    property var pageList: JSON.parse(settings.pages || "[]")
    property var itemList: JSON.parse(settings.items || "[]")
    property var pinnedBar: JSON.parse(settings.pinned || "null")
    property var question: JSON.parse(settings.dialog || "null")
    readonly property bool maximized: visibility === Window.Maximized
    property string activeCategory: ""
    readonly property var shownPages: {
        const query = search.text.trim().toLowerCase()
        if (query !== "") {
            return pageList.filter(p => (p.name + " " + p.words + " " + p.group).toLowerCase().indexOf(query) >= 0)
        }
        if (activeCategory !== "") {
            const parent = pageList.find(p => p.id === activeCategory)
            const children = pageList.filter(p => p.parent === activeCategory)
            return parent ? [parent].concat(children) : children
        }
        return pageList.filter(p => !p.parent)
    }
    readonly property var sidebarRows: {
        const rows = []
        let lastGroup = ""
        const searching = search.text.trim() !== ""
        for (let i = 0; i < shownPages.length; i++) {
            const p = shownPages[i]
            if (!searching && activeCategory === "" && p.group && p.group !== lastGroup) {
                rows.push({ isHeader: true, title: p.group })
                lastGroup = p.group
            }
            rows.push(Object.assign({ isHeader: false }, p))
        }
        return rows
    }

    title: "Frigg — " + tr("Settings")
    width: 1040
    height: 720
    minimumWidth: Math.min(720, Math.max(1, Screen.width - 24))
    minimumHeight: Math.min(480, Math.max(1, Screen.height - 24))
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    SettingsModel { id: settings }

    function tr(text) { return look.tr(text) }
    function act(action, value) { settings.act(action, JSON.stringify(value)); look.reload() }
    function fitToScreen() {
        const maxWidth = Math.max(1, Screen.width - 24)
        const maxHeight = Math.max(1, Screen.height - 24)
        if (width > maxWidth) width = maxWidth
        if (height > maxHeight) height = maxHeight
        // A mode or scale change can also leave the window's old coordinates outside
        // the screen. Wayland compositors may ignore client positioning requests, but
        // this keeps the window reachable on backends that honor them.
        const minX = Screen.virtualX + 12
        const minY = Screen.virtualY + 12
        const maxX = Math.max(minX, Screen.virtualX + Screen.width - width - 12)
        const maxY = Math.max(minY, Screen.virtualY + Screen.height - height - 12)
        x = Math.max(minX, Math.min(x, maxX))
        y = Math.max(minY, Math.min(y, maxY))
    }
    Component.onCompleted: fitToScreen()
    // Wayland scale changes can reduce the logical screen size while this window stays open.
    Timer { interval: 500; running: win.visible; repeat: true; onTriggered: win.fitToScreen() }

    // A different page starts at its top, and syncs drill-down sidebar if navigating to a sub-page.
    Connections {
        target: settings
        function onFreshChanged() {
            page.contentY = 0
            search.text = ""
            const cur = win.pageList.find(p => p.id === settings.page)
            if (cur && cur.parent)
                win.activeCategory = cur.parent
            else
                win.activeCategory = ""
        }
        function onActivationChanged() {
            win.visible = true
            if (win.visibility === Window.Minimized) win.visibility = Window.Windowed
            win.raise()
            win.requestActivate()
        }
    }
    Timer { interval: 250; running: true; repeat: true; onTriggered: settings.tick() }
    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }

    onQuestionChanged: {
        if (question !== null && !ask.opened)
            ask.open()
        else if (question === null && ask.opened)
            ask.close()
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

            WindowBar {
                Layout.fillWidth: true
                shell: look
                window: win
                title: "Frigg — " + win.tr("Settings")
                iconName: "preferences-system"
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // ---- Sidebar: search, drill-down header, then grouped pages.
                Rectangle {
                    Layout.fillHeight: true
                    Layout.preferredWidth: 252
                    color: "transparent"
                    Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: look.alpha(look.border, 0.8) }

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 12
                        anchors.leftMargin: 14
                        spacing: 8

                        TextField {
                            id: search
                            Layout.fillWidth: true
                            implicitHeight: 34
                            placeholderText: win.tr("Search…")
                            placeholderTextColor: look.dim
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                            leftPadding: 34
                            selectByMouse: true
                            selectionColor: look.alpha(look.accent, 0.45)
                            background: Rectangle {
                                radius: 10
                                color: look.alpha(look.raised, 0.75)
                                border.width: search.activeFocus ? 2 : 1
                                border.color: search.activeFocus ? look.accent : look.alpha(look.border, 0.9)
                            }
                            IconImage {
                                anchors.left: parent.left
                                anchors.leftMargin: 10
                                anchors.verticalCenter: parent.verticalCenter
                                name: "system-search-symbolic"
                                width: 16; height: 16
                                sourceSize: Qt.size(16, 16)
                                color: look.dim
                            }
                            onAccepted: if (win.shownPages.length > 0) settings.open(win.shownPages[0].id)
                            Keys.onEscapePressed: text = ""
                        }

                        // Sub-category drill-down Back header (e.g. "< Display & Monitor")
                        Rectangle {
                            visible: win.activeCategory !== "" && search.text.trim() === ""
                            Layout.fillWidth: true
                            implicitHeight: 34
                            radius: 10
                            color: backCatArea.containsMouse ? look.alpha(look.raised, 0.75) : "transparent"
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 6
                                anchors.rightMargin: 8
                                spacing: 6
                                IconImage {
                                    name: "go-previous-symbolic"
                                    Layout.preferredWidth: 15; Layout.preferredHeight: 15; sourceSize: Qt.size(15, 15)
                                    color: look.text
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: {
                                        const found = win.pageList.find(p => p.id === win.activeCategory)
                                        return found ? found.name : ""
                                    }
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(13 * look.textScale)
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                            }
                            MouseArea {
                                id: backCatArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: win.activeCategory = ""
                            }
                        }

                        ListView {
                            id: sidebar
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            spacing: 2
                            model: win.sidebarRows
                            boundsBehavior: Flickable.StopAtBounds
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                            delegate: Item {
                                id: sideRow
                                required property var modelData
                                width: sidebar.width - 8
                                height: modelData.isHeader ? 28 : 36

                                // Section group header with horizontal rule (Plasma 6 style)
                                RowLayout {
                                    visible: sideRow.modelData.isHeader
                                    anchors.fill: parent
                                    anchors.leftMargin: 6
                                    anchors.rightMargin: 6
                                    anchors.topMargin: 8
                                    spacing: 8
                                    Text {
                                        text: sideRow.modelData.title || ""
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(11 * look.textScale)
                                        font.weight: Font.DemiBold
                                    }
                                    Rectangle {
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 1
                                        color: look.alpha(look.border, 0.7)
                                    }
                                }

                                // Page row (with optional inline Bluetooth toggle or '>' chevron)
                                Rectangle {
                                    id: pageItem
                                    visible: !sideRow.modelData.isHeader
                                    readonly property bool current: !sideRow.modelData.isHeader && sideRow.modelData.id === settings.page
                                    anchors.fill: parent
                                    radius: 10
                                    color: current ? look.alpha(look.accent, 0.24) : pageArea.containsMouse ? look.alpha(look.raised, 0.7) : "transparent"
                                    MouseArea {
                                        id: pageArea
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            const id = sideRow.modelData.id
                                            const drill = !!sideRow.modelData.hasChildren && win.activeCategory === "" && search.text.trim() === ""
                                            settings.open(id)
                                            if (drill)
                                                win.activeCategory = id
                                        }
                                    }
                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 10
                                        anchors.rightMargin: 8
                                        spacing: 10
                                        IconImage {
                                            name: sideRow.modelData.icon || ""
                                            Layout.preferredWidth: 18
                                            Layout.preferredHeight: 18
                                            sourceSize: Qt.size(18, 18)
                                            color: pageItem.current ? look.accent : look.text
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: sideRow.modelData.name || ""
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(13 * look.textScale)
                                            font.weight: pageItem.current ? Font.DemiBold : Font.Normal
                                            elide: Text.ElideRight
                                        }
                                        // Inline Bluetooth toggle switch right in the sidebar
                                        Rectangle {
                                            visible: !sideRow.modelData.isHeader && sideRow.modelData.id === "bluetooth" && settings.bluetoothOn >= 0
                                            Layout.preferredWidth: 32
                                            Layout.preferredHeight: 18
                                            radius: 9
                                            color: settings.bluetoothOn === 1 ? look.accent : look.alpha(look.raised, 0.95)
                                            border.width: 1
                                            border.color: settings.bluetoothOn === 1 ? look.accent : look.alpha(look.border, 0.9)
                                            Rectangle {
                                                x: settings.bluetoothOn === 1 ? 16 : 2
                                                y: 2
                                                width: 14; height: 14; radius: 7
                                                color: settings.bluetoothOn === 1 ? look.accentInk : look.text
                                                Behavior on x { NumberAnimation { duration: 120 } }
                                            }
                                            MouseArea {
                                                anchors.fill: parent
                                                cursorShape: Qt.PointingHandCursor
                                                onClicked: settings.toggleBluetooth()
                                            }
                                        }
                                        // Drill-down chevron '>'
                                        IconImage {
                                            visible: !sideRow.modelData.isHeader && !!sideRow.modelData.hasChildren && win.activeCategory === "" && search.text.trim() === ""
                                            name: "go-next-symbolic"
                                            Layout.preferredWidth: 13
                                            Layout.preferredHeight: 13
                                            sourceSize: Qt.size(13, 13)
                                            color: look.dim
                                        }
                                    }
                                    Accessible.role: Accessible.PageTab
                                    Accessible.name: sideRow.modelData.name || ""
                                }
                            }
                        }
                    }
                }

                // ---- The page
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 0

                    // What must stay in sight: "Keep these settings?" while a display change is on trial.
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.margins: 14
                        Layout.bottomMargin: 0
                        visible: win.pinnedBar !== null
                        implicitHeight: pinnedRow.implicitHeight + 20
                        radius: 12
                        color: look.alpha(look.accent, 0.18)
                        border.width: 1
                        border.color: look.alpha(look.accent, 0.5)
                        RowLayout {
                            id: pinnedRow
                            anchors.fill: parent
                            anchors.margins: 10
                            anchors.leftMargin: 16
                            spacing: 10
                            Text {
                                Layout.fillWidth: true
                                text: win.pinnedBar ? win.pinnedBar.text : ""
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                font.weight: Font.DemiBold
                                wrapMode: Text.WordWrap
                            }
                            Repeater {
                                model: win.pinnedBar ? win.pinnedBar.buttons : []
                                delegate: SettingsControl {
                                    required property var modelData
                                    shell: look
                                    backend: settings
                                    control: modelData
                                }
                            }
                        }
                    }

                    Flickable {
                        id: page
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        contentWidth: width
                        contentHeight: column.implicitHeight + 48
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        Column {
                            id: column
                            x: Math.max(24, (page.width - width) / 2)
                            y: 12
                            width: Math.min(780, page.width - 48)
                            spacing: 8

                            Text {
                                width: parent.width
                                bottomPadding: 4
                                text: {
                                    const found = win.pageList.find(p => p.id === settings.page)
                                    return found ? found.name : ""
                                }
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(24 * look.textScale)
                                font.weight: Font.Bold
                                Accessible.role: Accessible.Heading
                                Accessible.name: text
                            }
                            Repeater {
                                model: win.itemList
                                delegate: SettingsItem {
                                    required property var modelData
                                    width: column.width
                                    shell: look
                                    backend: settings
                                    item: modelData
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- A question from the page: a password, a confirmation.
    Popup {
        id: ask
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(500, parent ? parent.width - 80 : 500)
        modal: true
        focus: true
        padding: 24
        closePolicy: Popup.CloseOnEscape
        readonly property var q: win.question || ({})
        readonly property bool busy: !!q.busy

        function accept() {
            if (!busy)
                settings.answer(true, JSON.stringify({ text: field.text, name: nameField.text }))
        }
        onAboutToShow: {
            field.text = ""
            nameField.text = ""
            Qt.callLater(() => (nameField.visible ? nameField : field.visible ? field : acceptButton).forceActiveFocus())
        }
        // Closed with Esc: the page hears "no".
        onClosed: if (win.question !== null) settings.answer(false, "{}")

        Overlay.modal: Rectangle { color: "#66000000" }
        background: Rectangle {
            radius: 18
            color: look.panel
            border.width: look.contrast ? 2 : 1
            border.color: ask.q.danger ? "#EBCB8B" : look.alpha(look.accent, 0.35)
        }

        contentItem: ColumnLayout {
            spacing: 14
            Text {
                Layout.fillWidth: true
                text: ask.q.title || ""
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(18 * look.textScale)
                font.weight: Font.Bold
                wrapMode: Text.WordWrap
            }
            Text {
                Layout.fillWidth: true
                text: ask.q.text || ""
                visible: text !== ""
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                wrapMode: Text.WordWrap
                lineHeight: 1.2
            }
            SettingsField {
                id: nameField
                Layout.fillWidth: true
                shell: look
                visible: (ask.q.name || "") !== ""
                enabled: !ask.busy
                placeholderText: ask.q.name || ""
                onAccepted: field.visible ? field.forceActiveFocus() : ask.accept()
            }
            SettingsField {
                id: field
                Layout.fillWidth: true
                shell: look
                visible: (ask.q.field || "") !== ""
                enabled: !ask.busy
                placeholderText: ask.q.field || ""
                echoMode: ask.q.password && !peek.checked ? TextInput.Password : TextInput.Normal
                rightPadding: ask.q.password ? 40 : 12
                onAccepted: ask.accept()
                // Show what was typed.
                AbstractButton {
                    id: peek
                    visible: !!ask.q.password
                    checkable: true
                    anchors.right: parent.right
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    width: 26; height: 26
                    Accessible.name: win.tr("Show the password")
                    contentItem: IconImage {
                        name: peek.checked ? "view-conceal-symbolic" : "view-reveal-symbolic"
                        sourceSize: Qt.size(16, 16)
                        color: look.dim
                    }
                    background: Item {}
                }
            }
            Text {
                Layout.fillWidth: true
                text: ask.q.error || ""
                visible: text !== ""
                color: "#E0868E"
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                wrapMode: Text.WordWrap
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 10
                BusyIndicator {
                    visible: ask.busy
                    running: ask.busy
                    Layout.preferredWidth: 26
                    Layout.preferredHeight: 26
                }
                StoreButton {
                    shell: look
                    text: win.tr("Cancel")
                    onClicked: settings.answer(false, "{}")
                }
                StoreButton {
                    id: acceptButton
                    shell: look
                    busy: ask.busy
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

    ResizeHandles { window: win }
}
