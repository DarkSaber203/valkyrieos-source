import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// The left side of Files: search, the places, favorites, the network and the drives.
// Right-clicks ask the window for a place's menu.
Flickable {
    id: root
    required property var shell
    required property var files
    property var info: ({})
    property var place: ({})
    property bool showPlaces: true
    property bool showFavorites: true
    property bool showNetwork: true
    property bool showDrives: true
    property alias searchField: search
    signal placeMenu(string kind, string value, var item, real x, real y)
    signal unlockRequested(string object)
    signal vaultsRequested()
    // Files dropped on a place: a folder or drive to move them into, or the Trash.
    signal dropped(var drop, string kind, string value)

    contentHeight: column.implicitHeight + 24
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

    component Heading: Text {
        Layout.fillWidth: true
        Layout.topMargin: 10
        Layout.leftMargin: 8
        color: root.shell.dim
        font.family: "Inter"
        font.pixelSize: Math.round(12 * root.shell.textScale)
        font.weight: Font.DemiBold
    }

    component PlaceRow: Rectangle {
        id: row
        property string label: ""
        property string icon: ""
        property bool current: false
        property string tip: ""
        property string kind: ""
        property string value: ""
        signal activated()
        Layout.fillWidth: true
        implicitHeight: 34
        radius: 10
        color: current || placeDrop.containsDrag ? root.shell.alpha(root.shell.accent, 0.22) : area.containsMouse ? root.shell.alpha(root.shell.raised, 0.7) : "transparent"
        DropArea {
            id: placeDrop
            property bool copyAction: false
            anchors.fill: parent
            enabled: row.kind === "trash" || ((row.kind === "folder" || row.kind === "drive") && row.value !== "")
            keys: ["text/uri-list"]
            onEntered: drag => copyAction = drag.proposedAction === Qt.CopyAction
            onPositionChanged: drag => copyAction = drag.proposedAction === Qt.CopyAction
            onDropped: drop => root.dropped(drop, row.kind, row.value)
            Rectangle {
                anchors.centerIn: parent
                visible: placeDrop.containsDrag
                radius: 7
                color: root.shell.alpha(root.shell.bg, 0.94)
                border.color: root.shell.alpha(root.shell.accent, 0.5)
                implicitWidth: placeDropHint.implicitWidth + 12
                implicitHeight: placeDropHint.implicitHeight + 8
                Text {
                    id: placeDropHint
                    anchors.centerIn: parent
                    text: row.kind === "trash" ? root.shell.tr("Move to Trash")
                        : placeDrop.copyAction ? root.shell.tr("Copy here") : root.shell.tr("Move here")
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(11 * root.shell.textScale)
                    font.weight: Font.DemiBold
                }
            }
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: 10
            IconImage {
                name: row.icon
                Layout.preferredWidth: 16
                Layout.preferredHeight: 16
                sourceSize: Qt.size(16, 16)
                color: row.current ? root.shell.accent : root.shell.text
            }
            Text {
                Layout.fillWidth: true
                text: row.label
                color: root.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
                font.weight: row.current ? Font.DemiBold : Font.Normal
                elide: Text.ElideRight
            }
        }
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton) {
                    if (row.kind !== "")
                        root.placeMenu(row.kind, row.value, row, mouse.x, mouse.y)
                } else {
                    row.activated()
                }
            }
        }
        ToolTip.visible: tip !== "" && area.containsMouse
        ToolTip.delay: 600
        ToolTip.text: tip
        Accessible.role: Accessible.Button
        Accessible.name: label
    }

    ColumnLayout {
        id: column
        x: 12
        y: 12
        width: root.width - 22
        spacing: 2

        SettingsField {
            id: search
            Layout.fillWidth: true
            Layout.bottomMargin: 4
            shell: root.shell
            enabled: root.place.kind !== "network"
            placeholderText: root.shell.tr("Search")
            leftPadding: 34
            IconImage {
                anchors.left: parent.left
                anchors.leftMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                name: "system-search-symbolic"
                width: 16; height: 16
                sourceSize: Qt.size(16, 16)
                color: root.shell.dim
            }
            onTextChanged: root.files.filter(text)
            Keys.onEscapePressed: text = ""
        }

        FilesCombo {
            shell: root.shell
            Layout.fillWidth: true
            Layout.bottomMargin: 4
            model: [root.shell.tr("All files"), root.shell.tr("Folders"), root.shell.tr("Images"), root.shell.tr("Videos"), root.shell.tr("Audio"), root.shell.tr("Documents"), root.shell.tr("Code")]
            currentIndex: ["all", "folders", "images", "videos", "audio", "documents", "code"].indexOf(root.files.filesSearchKind)
            onActivated: index => root.files.setPreference("search_kind", ["all", "folders", "images", "videos", "audio", "documents", "code"][index])
            Accessible.name: root.shell.tr("Filter search results by type")
        }

        FilesCombo {
            shell: root.shell
            Layout.fillWidth: true
            Layout.bottomMargin: 4
            visible: search.text !== "" && (root.place.kind === "folder" || root.place.kind === "trash")
            model: [root.shell.tr("Case insensitive"), root.shell.tr("Case sensitive")]
            currentIndex: root.files.filesSearchCaseSensitive ? 1 : 0
            onActivated: index => root.files.setPreference("search_case_sensitive", index === 1 ? "true" : "false")
            Accessible.name: root.shell.tr("Choose search case sensitivity")
        }

        FilesCombo {
            shell: root.shell
            Layout.fillWidth: true
            Layout.bottomMargin: 4
            visible: root.place.kind === "folder" && !root.place.remote && root.files.filesSearchRecursive && search.text !== ""
            model: [root.shell.tr("File names only"), root.shell.tr("File names and contents")]
            currentIndex: root.files.filesSearchContents ? 1 : 0
            onActivated: index => root.files.setPreference("search_contents", index === 1 ? "true" : "false")
            Accessible.name: root.shell.tr("Search file names and contents")
        }

        Text {
            Layout.fillWidth: true
            Layout.bottomMargin: 4
            visible: root.place.kind === "folder" && !root.place.remote && root.files.filesSearchRecursive
                && search.text !== "" && root.files.filesSearchContents
            text: root.shell.tr("Text files only · up to 512 KiB per file and 32 MiB per search")
            color: root.shell.dim
            font.family: "Inter"
            font.pixelSize: Math.round(10 * root.shell.textScale)
            wrapMode: Text.Wrap
        }

        FilesCombo {
            shell: root.shell
            Layout.fillWidth: true
            Layout.bottomMargin: 8
            visible: root.place.kind === "folder" && !root.place.remote && root.files.filesSearchRecursive && search.text !== ""
            model: [root.shell.tr("Any time"), root.shell.tr("Past 24 hours"), root.shell.tr("Past 7 days"), root.shell.tr("Past 30 days"), root.shell.tr("Past year")]
            currentIndex: ["any", "day", "week", "month", "year"].indexOf(root.files.filesSearchDate)
            onActivated: index => root.files.setPreference("search_date", ["any", "day", "week", "month", "year"][index])
            Accessible.name: root.shell.tr("Filter search results by modified date")
        }

        FilesCombo {
            shell: root.shell
            Layout.fillWidth: true
            Layout.bottomMargin: 8
            visible: root.place.kind === "folder" && !root.place.remote && search.text !== ""
            model: [root.shell.tr("Any size"), root.shell.tr("Empty files"), root.shell.tr("1 byte to 1 MiB"), root.shell.tr("1–100 MiB"), root.shell.tr("100 MiB–1 GiB"), root.shell.tr("Over 1 GiB")]
            currentIndex: ["any", "empty", "small", "medium", "large", "huge"].indexOf(root.files.filesSearchSize)
            onActivated: index => root.files.setPreference("search_size", ["any", "empty", "small", "medium", "large", "huge"][index])
            Accessible.name: root.shell.tr("Filter search results by file size")
        }

        Heading { text: root.shell.tr("Places"); visible: root.showPlaces }
        Repeater {
            model: root.showPlaces ? (root.info.places || []) : []
            visible: root.showPlaces
            delegate: PlaceRow {
                required property var modelData
                label: modelData.name
                icon: modelData.icon
                current: root.place.kind === "folder" && root.place.path === modelData.path
                kind: "folder"
                value: modelData.path
                onActivated: root.files.go(modelData.path)
            }
        }
        PlaceRow {
            visible: root.showPlaces
            label: root.shell.tr("Trash")
            icon: root.info.trashFull ? "user-trash-full-symbolic" : "user-trash-symbolic"
            current: root.place.kind === "trash"
            kind: "trash"
            onActivated: root.files.goTrash()
        }

        PlaceRow {
            label: root.shell.tr("Vaults")
            icon: "changes-prevent-symbolic"
            onActivated: root.vaultsRequested()
        }

        Heading {
            text: root.shell.tr("Favorites")
            visible: root.showFavorites && (root.info.favorites || []).length > 0
        }
        Repeater {
            model: root.showFavorites ? (root.info.favorites || []) : []
            visible: root.showFavorites
            delegate: PlaceRow {
                required property var modelData
                label: modelData.name
                icon: "starred-symbolic"
                tip: modelData.path
                current: root.place.kind === "folder" && root.place.path === modelData.path
                kind: "folder"
                value: modelData.path
                onActivated: root.files.go(modelData.path)
            }
        }

        Heading { text: root.shell.tr("Network"); visible: root.showNetwork }
        PlaceRow {
            visible: root.showNetwork
            label: root.shell.tr("Browse Network")
            icon: "network-workgroup-symbolic"
            current: root.place.kind === "network"
            kind: "network"
            onActivated: root.files.goNetwork()
        }
        Repeater {
            model: root.showNetwork ? (root.info.servers || []) : []
            visible: root.showNetwork
            delegate: PlaceRow {
                required property var modelData
                label: modelData.name
                icon: "network-server-symbolic"
                tip: modelData.address
                kind: "server"
                value: modelData.address
                onActivated: root.files.connect(modelData.address)
            }
        }

        // Shares from /etc/fstab or mounted in a terminal (a NAS, for instance).
        Heading {
            text: root.shell.tr("Network drives")
            visible: root.showNetwork && (root.info.shares || []).length > 0
        }
        Repeater {
            model: root.showNetwork ? (root.info.shares || []) : []
            visible: root.showNetwork
            delegate: PlaceRow {
                required property var modelData
                label: modelData.name
                icon: "folder-remote-symbolic"
                tip: modelData.tip
                current: root.place.kind === "folder" && root.place.path === modelData.path
                kind: "folder"
                value: modelData.path
                onActivated: root.files.go(modelData.path)
            }
        }

        // eXtern OS-style "Mounted Drives": a large drive picture, the name over a thick bar that
        // goes from green (plenty of room) through amber to red (nearly full); the open or
        // hovered drive sits on a raised card.
        Heading {
            text: root.shell.tr("Mounted Drives")
            visible: root.showDrives && (root.info.drives || []).length > 0
        }
        Repeater {
            model: root.showDrives ? (root.info.drives || []) : []
            visible: root.showDrives
            delegate: Rectangle {
                id: drive
                required property var modelData
                readonly property bool open: modelData.path !== ""
                readonly property bool current: open && root.place.kind === "folder" && root.place.path === modelData.path
                // Only drives that can be unplugged have a menu with Eject.
                readonly property string kind: modelData.encrypted ? "encrypted" : open && modelData.object ? "drive" : open ? "folder" : ""
                readonly property color barColour: modelData.fullness === "full" ? "#BF616A"
                    : modelData.fullness === "filling" ? "#EBCB8B" : root.shell.positive
                Layout.fillWidth: true
                Layout.topMargin: 2
                implicitHeight: 60
                radius: 12
                color: driveDrop.containsDrag ? root.shell.alpha(root.shell.accent, 0.22)
                     : current ? root.shell.alpha(root.shell.raised, 0.95)
                     : driveArea.containsMouse ? root.shell.alpha(root.shell.raised, 0.65) : "transparent"
                border.width: current ? 1 : 0
                border.color: root.shell.alpha(root.shell.accent, 0.45)

                DropArea {
                    id: driveDrop
                    property bool copyAction: false
                    anchors.fill: parent
                    enabled: drive.open
                    keys: ["text/uri-list"]
                    onEntered: drag => copyAction = drag.proposedAction === Qt.CopyAction
                    onPositionChanged: drag => copyAction = drag.proposedAction === Qt.CopyAction
                    onDropped: drop => root.dropped(drop, drive.kind, drive.modelData.path)
                    Rectangle {
                        anchors.centerIn: parent
                        visible: driveDrop.containsDrag
                        radius: 7
                        color: root.shell.alpha(root.shell.bg, 0.94)
                        border.color: root.shell.alpha(root.shell.accent, 0.5)
                        implicitWidth: driveDropHint.implicitWidth + 12
                        implicitHeight: driveDropHint.implicitHeight + 8
                        Text {
                            id: driveDropHint
                            anchors.centerIn: parent
                            text: driveDrop.copyAction ? root.shell.tr("Copy here") : root.shell.tr("Move here")
                            color: root.shell.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * root.shell.textScale)
                            font.weight: Font.DemiBold
                        }
                    }
                }
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 10
                    spacing: 10
                    IconImage {
                        name: drive.modelData.picture || drive.modelData.icon
                        Layout.preferredWidth: 40
                        Layout.preferredHeight: 40
                        sourceSize: Qt.size(48, 48)
                        opacity: drive.open ? 1 : 0.6
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 5
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            Text {
                                Layout.fillWidth: true
                                text: drive.modelData.name
                                color: root.shell.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * root.shell.textScale)
                                font.weight: drive.current ? Font.DemiBold : Font.Medium
                                elide: Text.ElideRight
                            }
                            Text {
                                text: drive.open ? (drive.modelData.free || "")
                                    : drive.modelData.encrypted ? root.shell.tr("Locked") : root.shell.tr("Not open")
                                color: root.shell.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(10 * root.shell.textScale)
                            }
                        }
                        Rectangle {
                            visible: drive.open
                            Layout.fillWidth: true
                            implicitHeight: 5
                            radius: 3
                            color: root.shell.alpha(root.shell.text, 0.14)
                            Rectangle {
                                width: parent.width * Math.max(0, Math.min(1, drive.modelData.used || 0))
                                height: parent.height
                                radius: 3
                                color: drive.barColour
                            }
                        }
                    }
                }
                MouseArea {
                    id: driveArea
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onClicked: mouse => {
                        if (mouse.button === Qt.RightButton) {
                            // A locked drive has no folder yet: its menu acts on the UDisks object.
                            if (drive.kind !== "")
                                root.placeMenu(drive.kind, drive.kind === "encrypted" ? drive.modelData.object : drive.modelData.path,
                                               drive, mouse.x, mouse.y)
                        } else if (drive.modelData.encrypted) {
                            root.unlockRequested(drive.modelData.object)
                        } else if (drive.open) {
                            root.files.go(drive.modelData.path)
                        } else {
                            root.files.mount(drive.modelData.object)
                        }
                    }
                }
                ToolTip.visible: (drive.modelData.tip || "") !== "" && driveArea.containsMouse
                ToolTip.delay: 600
                ToolTip.text: drive.modelData.tip || ""
                Accessible.role: Accessible.Button
                Accessible.name: drive.modelData.name
            }
        }
    }
}
