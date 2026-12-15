import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// The secondary pane in Yggdrasil's F3 split view. The main pane remains the full Files view.
Rectangle {
    id: root
    required property var shell
    required property var files
    required property var otherFiles
    property var place: JSON.parse(files.place || "{}")
    property var items: JSON.parse(files.items || "[]")
    property var otherPlace: JSON.parse(otherFiles.place || "{}")
    property var selected: ({})
    signal focusRequested()

    color: "transparent"
    border.width: 1
    border.color: shell.alpha(shell.border, 0.8)

    function selectedPaths() {
        return items.filter(item => selected[item.path]).map(item => item.path)
    }
    function choose(path, modifiers) {
        const next = (modifiers & Qt.ControlModifier) ? Object.assign({}, selected) : ({})
        if ((modifiers & Qt.ControlModifier) && next[path])
            delete next[path]
        else
            next[path] = true
        selected = next
    }
    function sendSelection(move) {
        const paths = selectedPaths()
        if (paths.length === 0 || place.kind !== "folder" || otherPlace.kind !== "folder")
            return
        // Straight to the other pane's folder, as a drop would: the clipboard is left alone.
        otherFiles.act("drop", JSON.stringify(paths), JSON.stringify({ to: otherPlace.path, copy: !move }))
        selected = ({})
    }
    function refreshSelection() {
        const live = ({})
        for (const item of items) {
            if (selected[item.path]) live[item.path] = true
        }
        selected = live
    }

    Connections {
        target: files
        function onRevisionChanged() { root.refreshSelection() }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6

        RowLayout {
            Layout.fillWidth: true
            spacing: 2
            AbstractButton {
                id: backButton
                implicitWidth: 30; implicitHeight: 30
                enabled: !!root.place.back
                contentItem: IconImage { name: "go-previous-symbolic"; sourceSize: Qt.size(16, 16); color: root.shell.text }
                background: Rectangle { radius: 15; color: backButton.hovered ? root.shell.alpha(root.shell.accent, 0.16) : "transparent" }
                onClicked: root.files.back()
                ToolTip.visible: hovered
                ToolTip.text: root.shell.tr("Back")
            }
            AbstractButton {
                id: upButton
                implicitWidth: 30; implicitHeight: 30
                enabled: !!root.place.up
                contentItem: IconImage { name: "go-up-symbolic"; sourceSize: Qt.size(16, 16); color: root.shell.text }
                background: Rectangle { radius: 15; color: upButton.hovered ? root.shell.alpha(root.shell.accent, 0.16) : "transparent" }
                onClicked: root.files.up()
                ToolTip.visible: hovered
                ToolTip.text: root.shell.tr("Up")
            }
            TextField {
                id: pathField
                Layout.fillWidth: true
                implicitHeight: 32
                text: root.place.path || root.place.name || ""
                color: root.shell.text
                selectByMouse: true
                font.family: "Inter"
                font.pixelSize: Math.round(11 * root.shell.textScale)
                background: Rectangle {
                    radius: 9
                    color: root.shell.alpha(root.shell.raised, 0.65)
                    border.width: pathField.activeFocus ? 1 : 0
                    border.color: root.shell.accent
                }
                onAccepted: root.files.go(text)
                Accessible.name: root.shell.tr("Path")
            }
            AbstractButton {
                id: refreshButton
                implicitWidth: 30; implicitHeight: 30
                contentItem: IconImage { name: "view-refresh-symbolic"; sourceSize: Qt.size(16, 16); color: root.shell.text }
                background: Rectangle { radius: 15; color: refreshButton.hovered ? root.shell.alpha(root.shell.accent, 0.16) : "transparent" }
                onClicked: root.files.act("refresh", "[]", "")
                ToolTip.visible: hovered
                ToolTip.text: root.shell.tr("Refresh")
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Text {
                Layout.fillWidth: true
                text: root.place.kind === "folder" ? root.place.name : root.shell.tr("Choose a folder")
                color: root.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(11 * root.shell.textScale)
                elide: Text.ElideMiddle
            }
            StoreButton {
                shell: root.shell
                text: root.shell.tr("Copy to other pane")
                enabled: root.selectedPaths().length > 0 && root.place.kind === "folder" && root.otherPlace.kind === "folder"
                onClicked: root.sendSelection(false)
            }
            StoreButton {
                shell: root.shell
                text: root.shell.tr("Move to other pane")
                enabled: root.selectedPaths().length > 0 && root.place.kind === "folder" && root.otherPlace.kind === "folder"
                onClicked: root.sendSelection(true)
            }
        }

        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: root.shell.alpha(root.shell.border, 0.8) }

        GridView {
            id: entries
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            cellWidth: Math.max(100, Math.min(160, width / Math.max(1, Math.floor(width / 130))))
            cellHeight: 116
            model: root.items
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            delegate: Rectangle {
                id: tile
                required property var modelData
                required property int index
                readonly property bool previewsEnabled: root.files.filesThumbnails && (modelData.dir
                    ? root.files.filesPreviewFolders
                    : modelData.video ? root.files.filesPreviewVideos : root.files.filesPreviewImages)
                width: entries.cellWidth
                height: entries.cellHeight
                radius: 12
                color: root.selected[modelData.path] ? root.shell.alpha(root.shell.accent, 0.25)
                    : area.containsMouse ? root.shell.alpha(root.shell.raised, 0.7) : "transparent"
                border.width: root.selected[modelData.path] ? 1 : 0
                border.color: root.shell.alpha(root.shell.accent, 0.7)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 7
                    spacing: 3
                    FilesPreview {
                        Layout.alignment: Qt.AlignHCenter
                        shell: root.shell
                        browser: root.files
                        item: tile.modelData
                        size: 48
                        thumbnailsEnabled: tile.previewsEnabled
                    }
                    Text {
                        Layout.fillWidth: true
                        text: tile.modelData.name
                        color: root.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(11 * root.shell.textScale)
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WrapAnywhere
                        maximumLineCount: 2
                        elide: Text.ElideMiddle
                    }
                }
                MouseArea {
                    id: area
                    anchors.fill: parent
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton
                    onClicked: mouse => {
                        root.focusRequested()
                        root.choose(tile.modelData.path, mouse.modifiers)
                    }
                    onDoubleClicked: {
                        if (tile.modelData.dir)
                            root.files.go(tile.modelData.path)
                        else
                            root.files.open(tile.modelData.path)
                    }
                }
                Accessible.role: Accessible.ListItem
                Accessible.name: tile.modelData.name
                Accessible.selected: !!root.selected[tile.modelData.path]
            }
            Text {
                anchors.centerIn: parent
                visible: root.items.length === 0
                text: root.place.kind === "folder" ? root.shell.tr("This folder is empty") : root.shell.tr("Choose a folder")
                color: root.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Text {
                Layout.fillWidth: true
                text: root.files.transferRunning
                    ? root.files.transferProgress + (root.files.transferQueueCount > 0
                        ? " · " + root.files.transferQueueCount + " " + root.shell.tr("queued") : "")
                    : root.files.status
                color: root.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(10 * root.shell.textScale)
                elide: Text.ElideRight
            }
            StoreButton {
                visible: root.files.transferRunning
                shell: root.shell
                text: root.shell.tr("Cancel")
                danger: true
                onClicked: root.files.cancelTransfer()
            }
            StoreButton {
                visible: root.files.transferQueueCount > 0
                shell: root.shell
                text: root.shell.tr("Clear queue")
                onClicked: root.files.clearTransferQueue()
            }
        }
    }
}
