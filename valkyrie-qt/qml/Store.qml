import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// The Store: apps from the Arch and CachyOS repositories, Flathub and, when turned on, the AUR.
// Installing, removing and updating happen here, with no terminal.
Window {
    id: win

    property var page: JSON.parse(store.listings || "{}")
    property var detail: store.detail === "" ? null : JSON.parse(store.detail)
    property var sections: JSON.parse(store.sections || "[]")
    property var updateList: JSON.parse(store.updates || "[]")
    property var working: JSON.parse(store.working || "{}")
    property var progress: JSON.parse(store.progress || "{}")
    // "store" (picks, sections, search, My Apps) or "updates".
    property string place: "store"
    readonly property bool maximized: visibility === Window.Maximized
    readonly property bool busy: Object.keys(working).length > 0

    title: "Sindri — " + tr("Store")
    width: 1120
    height: 740
    minimumWidth: 760
    minimumHeight: 520
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    StoreModel { id: store }

    function tr(text) { return look.tr(text) }
    function go(view) {
        place = "store"
        search.text = ""
        store.show(view)
        grid.positionViewAtBeginning()
    }
    function openUpdates() {
        place = "updates"
        store.open("")
        store.checkUpdates()
    }
    function askRemove(app) {
        confirm.app = app
        confirm.open()
    }

    // A new page starts at its top (also the first one, which arrives after the window opens).
    property string shownView: ""
    onPageChanged: {
        if (page.view !== shownView) {
            shownView = page.view || ""
            Qt.callLater(grid.positionViewAtBeginning)
        }
    }

    Component.onCompleted: {
        if (store.startPage === "updates")
            openUpdates()
    }
    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }
    // A finished job's message goes away by itself.
    Timer {
        id: messageTimer
        interval: 8000
        onTriggered: store.message = ""
    }
    Connections {
        target: store
        function onMessageChanged() { if (store.message !== "") messageTimer.restart() }
    }

    // ---- The window itself: rounded, slightly see-through, resizable from its edges.
    Rectangle {
        id: frame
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
                title: "Sindri — " + win.tr("Store")
                iconName: "org.valkyrieos.Store"

                TextField {
                    id: search
                    anchors.centerIn: parent
                    width: Math.min(460, parent.width - 20)
                    height: 34
                    placeholderText: win.tr("Search apps")
                    placeholderTextColor: look.dim
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    leftPadding: 36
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
                        anchors.leftMargin: 11
                        anchors.verticalCenter: parent.verticalCenter
                        name: "system-search-symbolic"
                        width: 16; height: 16
                        sourceSize: Qt.size(16, 16)
                        color: look.dim
                    }
                    onTextEdited: typing.restart()
                    onAccepted: { typing.stop(); win.runSearch() }
                    Keys.onEscapePressed: { text = ""; win.go("picks") }
                    Timer { id: typing; interval: 300; onTriggered: win.runSearch() }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // ---- Sidebar
                Rectangle {
                    Layout.fillHeight: true
                    Layout.preferredWidth: 220
                    color: "transparent"
                    Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: look.alpha(look.border, 0.8) }

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 12
                        anchors.leftMargin: 14
                        spacing: 2

                        SidebarItem { view: "picks"; label: win.tr("Picks"); icon: "starred-symbolic" }
                        Repeater {
                            model: win.sections
                            delegate: SidebarItem {
                                required property var modelData
                                view: modelData.id
                                label: modelData.name
                                icon: modelData.icon
                            }
                        }
                        Rectangle { Layout.fillWidth: true; Layout.topMargin: 6; Layout.bottomMargin: 6; Layout.preferredHeight: 1; color: look.alpha(look.border, 0.8) }
                        SidebarItem { view: "mine"; label: win.tr("My Apps"); icon: "view-grid-symbolic" }
                        SidebarItem {
                            view: "updates"
                            label: win.tr("Updates")
                            icon: "software-update-available-symbolic"
                            count: store.updateCount
                        }
                        Item { Layout.fillHeight: true }

                        // Where apps come from.
                        Text {
                            text: win.tr("Sources")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * look.textScale)
                            font.weight: Font.DemiBold
                        }
                        SourceRow {
                            label: "Flathub"
                            on: store.flathub
                            note: win.working["flathub"] !== undefined ? win.tr("Getting the list of apps…")
                                : store.flathub ? "" : win.tr("Not set up")
                            onToggled: (on) => { if (on) store.enableFlathub() }
                            locked: store.flathub || win.working["flathub"] !== undefined
                        }
                        SourceRow {
                            label: "AUR"
                            on: store.aur
                            note: store.aur ? win.tr("On: results in yellow") : win.tr("Off unless you turn it on")
                            warn: true
                            onToggled: (on) => { if (on) aurWarning.open(); else store.setAurEnabled(false) }
                        }
                    }
                }

                // ---- Content
                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true

                    // Grid of apps.
                    GridView {
                        id: grid
                        anchors.fill: parent
                        anchors.margins: 16
                        anchors.rightMargin: 4
                        visible: win.place === "store" && win.detail === null
                        clip: true
                        readonly property int columns: Math.max(1, Math.floor((width - 12) / 300))
                        cellWidth: (width - 12) / columns
                        cellHeight: 124
                        model: win.page.items || []
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        header: Column {
                            width: grid.width - 12
                            // The header grows when the first page arrives: keep showing its top.
                            onHeightChanged: if (grid.contentY < grid.originY + height) Qt.callLater(grid.positionViewAtBeginning)
                            spacing: 14
                            bottomPadding: 12
                            // The app of the day.
                            Rectangle {
                                width: parent.width
                                height: win.page.hero ? 150 : 0
                                visible: !!win.page.hero
                                radius: 18
                                gradient: Gradient {
                                    orientation: Gradient.Horizontal
                                    GradientStop { position: 0; color: look.alpha(look.accent, 0.32) }
                                    GradientStop { position: 1; color: look.alpha(look.raised, 0.85) }
                                }
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.margins: 24
                                    spacing: 22
                                    visible: !!win.page.hero
                                    StoreIcon { icon: win.page.hero ? win.page.hero.icon : ""; size: 96 }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 4
                                        Text {
                                            text: win.tr("App of the day")
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(12 * look.textScale)
                                        }
                                        Text {
                                            text: win.page.hero ? win.page.hero.name : ""
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(26 * look.textScale)
                                            font.weight: Font.Bold
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: win.page.hero ? win.page.hero.summary : ""
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(13 * look.textScale)
                                            elide: Text.ElideRight
                                        }
                                    }
                                    StoreButton {
                                        shell: look
                                        primary: true
                                        text: win.tr("See more")
                                        onClicked: store.open(win.page.hero.key)
                                    }
                                }
                            }
                            Text {
                                text: win.page.title || ""
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(20 * look.textScale)
                                font.weight: Font.Bold
                            }
                            Text {
                                visible: win.page.view === "search" && store.aur
                                text: win.tr("AUR results are at the end, marked in yellow.")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }
                        }

                        delegate: Item {
                            required property var modelData
                            width: grid.cellWidth
                            height: grid.cellHeight
                            StoreCard {
                                anchors.fill: parent
                                anchors.rightMargin: 12
                                anchors.bottomMargin: 12
                                shell: look
                                app: parent.modelData
                                progress: win.progress[app.key] || null
                                onOpened: store.open(app.key)
                                onInstall: win.install(app)
                                onLaunch: store.launch(app.key)
                            }
                        }

                        // Nothing to show.
                        Column {
                            anchors.centerIn: parent
                            spacing: 10
                            visible: grid.count === 0
                            Spinner {
                                anchors.horizontalCenter: parent.horizontalCenter
                                visible: store.loading
                            }
                            Text {
                                anchors.horizontalCenter: parent.horizontalCenter
                                text: store.loading ? win.tr("Reading the catalogue…")
                                    : win.page.view === "search" ? win.tr("Nothing found.")
                                    : win.page.view === "mine" ? win.tr("No apps installed from here yet.")
                                    : win.tr("Nothing here yet.")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(14 * look.textScale)
                            }
                        }
                    }

                    // The page of one app.
                    Flickable {
                        id: detailPage
                        anchors.fill: parent
                        anchors.margins: 20
                        visible: win.detail !== null
                        clip: true
                        contentHeight: detailColumn.implicitHeight
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar {}
                        readonly property var app: win.detail || ({})

                        ColumnLayout {
                            id: detailColumn
                            width: detailPage.width - 16
                            spacing: 16

                            StoreButton {
                                shell: look
                                text: "‹  " + win.tr("Back")
                                onClicked: store.open("")
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 22
                                StoreIcon { icon: detailPage.app.icon || ""; size: 96 }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 4
                                    Text {
                                        Layout.fillWidth: true
                                        text: detailPage.app.name || ""
                                        color: look.text
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(26 * look.textScale)
                                        font.weight: Font.Bold
                                        wrapMode: Text.WordWrap
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: detailPage.app.summary || ""
                                        color: look.text
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(14 * look.textScale)
                                        wrapMode: Text.WordWrap
                                    }
                                    Text {
                                        text: [detailPage.app.developer, detailPage.app.sourceName,
                                               detailPage.app.version].filter(s => !!s).join("  ·  ")
                                        color: detailPage.app.source === "aur" ? "#EBCB8B" : look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12 * look.textScale)
                                    }
                                }
                                ColumnLayout {
                                    spacing: 8
                                    StoreButton {
                                        Layout.alignment: Qt.AlignRight
                                        shell: look
                                        primary: true
                                        busy: !!detailPage.app.working || (detailPage.app.installed && !detailPage.app.canOpen)
                                        text: detailPage.app.working === "install" ? win.tr("Installing…")
                                            : detailPage.app.working === "remove" ? win.tr("Removing…")
                                            : !detailPage.app.installed ? win.tr("Install")
                                            : detailPage.app.canOpen ? win.tr("Open") : win.tr("Installed")
                                        onClicked: detailPage.app.installed ? store.launch(detailPage.app.key) : win.install(detailPage.app)
                                    }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        visible: !!detailPage.app.working
                                        spacing: 8
                                        StoreProgress {
                                            Layout.fillWidth: true
                                            shell: look
                                            active: !!detailPage.app.working
                                            percent: win.progress[detailPage.app.key] ? win.progress[detailPage.app.key].percent : null
                                        }
                                        Text {
                                            text: (win.progress[detailPage.app.key] ? win.progress[detailPage.app.key].displayPercent : 0) + "%"
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(11 * look.textScale)
                                        }
                                    }
                                    StoreButton {
                                        Layout.alignment: Qt.AlignRight
                                        shell: look
                                        danger: true
                                        visible: !!detailPage.app.installed && !detailPage.app.working
                                        text: win.tr("Remove")
                                        onClicked: win.askRemove(detailPage.app)
                                    }
                                }
                            }

                            // The AUR is built from scripts anyone can upload.
                            Rectangle {
                                Layout.fillWidth: true
                                visible: detailPage.app.source === "aur"
                                implicitHeight: aurNote.implicitHeight + 24
                                radius: 12
                                color: Qt.rgba(0.92, 0.80, 0.55, 0.14)
                                border.color: "#EBCB8B"
                                Text {
                                    id: aurNote
                                    anchors.fill: parent
                                    anchors.margins: 12
                                    wrapMode: Text.WordWrap
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    text: win.tr("This package comes from the AUR. Anyone can upload to it, and nobody checks it for you: installing it runs its build script on this computer. Look at its page and votes first.")
                                        + (detailPage.app.outOfDate ? "\n" + win.tr("It is flagged as out of date.") : "")
                                        + (detailPage.app.votes !== undefined ? "\n" + win.tr("Votes:") + " " + detailPage.app.votes : "")
                                }
                            }

                            Text {
                                Layout.fillWidth: true
                                visible: text !== ""
                                text: detailPage.app.description || ""
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                wrapMode: Text.WordWrap
                                lineHeight: 1.25
                            }

                            // Facts.
                            Rectangle {
                                Layout.fillWidth: true
                                implicitHeight: facts.implicitHeight + 28
                                radius: 14
                                color: look.alpha(look.raised, 0.6)
                                GridLayout {
                                    id: facts
                                    anchors.fill: parent
                                    anchors.margins: 14
                                    columns: 2
                                    columnSpacing: 18
                                    rowSpacing: 8
                                    Repeater {
                                        model: [
                                            [win.tr("Source"), detailPage.app.sourceName],
                                            [win.tr("Package"), detailPage.app.package],
                                            [win.tr("License"), detailPage.app.license],
                                            [win.tr("Website"), detailPage.app.homepage],
                                            [win.tr("AUR page"), detailPage.app.aurPage],
                                        ].filter(row => !!row[1])
                                        delegate: Repeater {
                                            id: factRow
                                            required property var modelData
                                            model: 2
                                            delegate: Text {
                                                required property int index
                                                readonly property bool link: index === 1 && factRow.modelData[1].startsWith("http")
                                                Layout.fillWidth: index === 1
                                                text: factRow.modelData[index]
                                                color: index === 0 ? look.dim : link ? look.accent : look.text
                                                font.family: "Inter"
                                                font.pixelSize: Math.round(12 * look.textScale)
                                                font.underline: link && linkArea.containsMouse
                                                elide: Text.ElideRight
                                                MouseArea {
                                                    id: linkArea
                                                    anchors.fill: parent
                                                    enabled: parent.link
                                                    hoverEnabled: true
                                                    cursorShape: Qt.PointingHandCursor
                                                    onClicked: store.openLink(parent.text)
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // The same app from somewhere else.
                            Flow {
                                Layout.fillWidth: true
                                spacing: 8
                                visible: (detailPage.app.also || []).length > 0
                                Text {
                                    text: win.tr("Also from:")
                                    color: look.dim
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    height: 30
                                    verticalAlignment: Text.AlignVCenter
                                }
                                Repeater {
                                    model: detailPage.app.also || []
                                    delegate: StoreButton {
                                        required property var modelData
                                        shell: look
                                        text: modelData.sourceName
                                        onClicked: store.open(modelData.key)
                                    }
                                }
                            }
                        }
                    }

                    // Updates.
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 20
                        visible: win.place === "updates" && win.detail === null
                        spacing: 14

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                Layout.fillWidth: true
                                text: win.tr("Updates")
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(20 * look.textScale)
                                font.weight: Font.Bold
                            }
                            StoreButton {
                                shell: look
                                text: win.tr("Check again")
                                busy: store.checking
                                onClicked: store.checkUpdates()
                            }
                            StoreButton {
                                shell: look
                                primary: true
                                visible: win.updateList.length > 0 && !store.live
                                busy: win.working["all"] !== undefined
                                text: win.working["all"] !== undefined ? win.tr("Updating…") : win.tr("Update all")
                                onClicked: store.updateAll()
                            }
                        }
                        Text {
                            Layout.fillWidth: true
                            visible: store.live
                            wrapMode: Text.WordWrap
                            text: win.tr("This is the live system: it runs from memory, so updates wait until ValkyrieOS is installed.")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }
                        StoreProgress {
                            Layout.fillWidth: true
                            shell: look
                            active: win.working["all"] !== undefined
                            percent: win.progress["all"] ? win.progress["all"].percent : null
                        }
                        ListView {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            spacing: 6
                            model: win.updateList
                            ScrollBar.vertical: ScrollBar {}
                            delegate: Rectangle {
                                required property var modelData
                                width: ListView.view.width - 12
                                height: modelData.working ? 78 : 46
                                radius: 12
                                color: look.alpha(look.raised, 0.55)
                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 14
                                    anchors.rightMargin: 14
                                    spacing: 4
                                    RowLayout {
                                        Layout.fillWidth: true
                                        Layout.fillHeight: true
                                        spacing: 12
                                        Text {
                                            Layout.fillWidth: true
                                            text: modelData.name
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(13 * look.textScale)
                                            elide: Text.ElideRight
                                        }
                                        Text {
                                            text: modelData.working ? modelData.displayPercent + "% · " + modelData.phase
                                                : (modelData.old ? modelData.old + "  →  " : "") + modelData.new
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(12 * look.textScale)
                                        }
                                        Text {
                                            Layout.preferredWidth: 110
                                            horizontalAlignment: Text.AlignRight
                                            text: modelData.sourceName
                                            color: modelData.sourceName === "AUR" ? "#EBCB8B" : look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(11 * look.textScale)
                                        }
                                    }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8
                                        StoreProgress { Layout.fillWidth: true; implicitHeight: 6; shell: look; active: modelData.working; percent: modelData.percent }
                                        Text {
                                            visible: modelData.working
                                            text: modelData.displayPercent + "%"
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(11 * look.textScale)
                                        }
                                    }
                                }
                            }
                            Column {
                                anchors.centerIn: parent
                                spacing: 10
                                visible: win.updateList.length === 0
                                Spinner {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    visible: store.checking
                                }
                                Text {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    text: store.checking ? win.tr("Looking for updates…") : win.tr("Everything is up to date.")
                                    color: look.dim
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(14 * look.textScale)
                                }
                            }
                        }
                    }
                }
            }

            // ---- What is happening: the running job's last line, or the last result.
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: visible ? 40 : 0
                visible: win.busy || store.message !== ""
                color: look.alpha(look.raised, 0.9)
                radius: win.maximized ? 0 : 17
                // Square on top, round at the bottom like the window.
                Rectangle { anchors.top: parent.top; width: parent.width; height: parent.radius; color: parent.color }
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 12
                    spacing: 10
                    Spinner {
                        size: 18
                        visible: win.busy
                    }
                    Text {
                        Layout.fillWidth: true
                        text: win.busy ? store.jobLine : store.message
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * look.textScale)
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }

    function runSearch() {
        if (search.text.trim() === "") {
            go("picks")
            return
        }
        place = "store"
        store.search(search.text)
        grid.positionViewAtBeginning()
    }
    // Flathub is set up by the first install from it.
    function install(app) { store.install(app.key) }

    ResizeHandles { window: win }

    // ---- Turning the AUR on: a clear warning first.
    StoreDialog {
        id: aurWarning
        shell: look
        title: win.tr("Turn on the AUR?")
        text: win.tr("The Arch User Repository has thousands of packages that are not in the official repositories. Anyone can upload one, and nobody checks them: installing an AUR package runs its build script on this computer, which could do anything. ValkyrieOS and Arch do not support them, and they can break with updates.\n\nOnly install AUR packages you trust, and look at their page first. AUR results will be marked in yellow. The tools to build them (yay) will be installed now.")
        accept: win.tr("Turn on the AUR")
        danger: true
        onAccepted: store.setAurEnabled(true)
    }
    StoreDialog {
        id: confirm
        property var app: ({})
        shell: look
        title: win.tr("Remove %1?").arg(app.name || "")
        text: app.source === "flathub" ? win.tr("Its settings stay in your home folder.")
            : win.tr("Anything it alone needed is removed too. Your files stay.")
        accept: win.tr("Remove")
        danger: true
        onAccepted: store.remove(app.key)
    }

    // A turning arc, in the accent colour.
    component Spinner: Item {
        id: spinner
        property int size: 32
        implicitWidth: size
        implicitHeight: size
        Canvas {
            id: arc
            anchors.fill: parent
            onPaint: {
                const ctx = getContext("2d")
                ctx.reset()
                ctx.lineWidth = Math.max(2, spinner.size / 10)
                ctx.lineCap = "round"
                ctx.strokeStyle = look.accent
                ctx.beginPath()
                ctx.arc(width / 2, height / 2, width / 2 - ctx.lineWidth, 0, Math.PI * 1.4)
                ctx.stroke()
            }
            RotationAnimator on rotation {
                from: 0; to: 360; duration: 900
                loops: Animation.Infinite
                running: spinner.visible
            }
        }
    }

    component SidebarItem: Rectangle {
        id: item
        property string view: ""
        property string label: ""
        property string icon: ""
        property int count: 0
        readonly property bool current: view === "updates" ? win.place === "updates"
            : win.place === "store" && win.page.view === view
        Layout.fillWidth: true
        implicitHeight: 36
        radius: 10
        color: current ? look.alpha(look.accent, 0.22) : area.containsMouse ? look.alpha(look.raised, 0.7) : "transparent"
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: 10
            IconImage {
                name: item.icon
                Layout.preferredWidth: 18
                Layout.preferredHeight: 18
                sourceSize: Qt.size(18, 18)
                color: item.current ? look.accent : look.text
            }
            Text {
                Layout.fillWidth: true
                text: item.label
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                font.weight: item.current ? Font.DemiBold : Font.Normal
                elide: Text.ElideRight
            }
            Rectangle {
                visible: item.count > 0
                implicitWidth: Math.max(22, countText.implicitWidth + 12)
                implicitHeight: 20
                radius: 10
                color: look.accent
                Text {
                    id: countText
                    anchors.centerIn: parent
                    text: item.count
                    color: look.accentInk
                    font.family: "Inter"
                    font.pixelSize: Math.round(11 * look.textScale)
                    font.weight: Font.Bold
                }
            }
        }
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            onClicked: item.view === "updates" ? win.openUpdates() : win.go(item.view)
        }
        Accessible.role: Accessible.Button
        Accessible.name: label
    }

    component SourceRow: Rectangle {
        id: row
        property string label: ""
        property string note: ""
        property bool on: false
        property bool warn: false
        property bool locked: false
        signal toggled(bool on)
        Layout.fillWidth: true
        implicitHeight: 46
        radius: 10
        color: "transparent"
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            spacing: 8
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Text {
                    text: row.label
                    color: row.warn && row.on ? "#EBCB8B" : look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                }
                Text {
                    Layout.fillWidth: true
                    visible: row.note !== ""
                    text: row.note
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(10 * look.textScale)
                    elide: Text.ElideRight
                }
            }
            // A switch.
            Rectangle {
                implicitWidth: 40
                implicitHeight: 22
                radius: 11
                opacity: row.locked ? 0.6 : 1
                color: row.on ? (row.warn ? "#EBCB8B" : look.accent) : look.alpha(look.raised, 1)
                border.color: look.border
                border.width: row.on ? 0 : 1
                Rectangle {
                    width: 16; height: 16; radius: 8
                    anchors.verticalCenter: parent.verticalCenter
                    x: row.on ? parent.width - width - 3 : 3
                    color: row.on ? look.accentInk : look.dim
                    Behavior on x { NumberAnimation { duration: 140 } }
                }
                MouseArea {
                    anchors.fill: parent
                    enabled: !row.locked
                    cursorShape: Qt.PointingHandCursor
                    onClicked: row.toggled(!row.on)
                }
                Accessible.role: Accessible.CheckBox
                Accessible.name: row.label
                Accessible.checked: row.on
            }
        }
    }
}
