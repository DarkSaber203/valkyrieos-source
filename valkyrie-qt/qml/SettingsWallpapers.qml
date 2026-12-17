import QtQuick
import QtQuick.Dialogs
import QtQuick.Controls.impl

// A bounded gallery inside Settings' scrolling page. Indices always refer to
// the original Rust list, including when a search or a filter hides some rows.
Column {
    id: gallery
    required property var shell
    required property var info
    signal action(var value)
    spacing: 10
    readonly property bool workshop: info.mode === "workshop"
    readonly property bool video: info.mode === "video"
    readonly property bool slides: info.mode === "slides"
    readonly property var initial: info.filter || ({})
    property string kind: initial.kind || ""
    property bool stars: !!initial.stars
    property int limit: initial.limit || 24
    readonly property int columns: Math.max(1, Math.floor((width + 12) / (176 * shell.textScale + 12)))
    readonly property real cardWidth: Math.floor((width + 12) / columns) - 12
    readonly property var matches: {
        const q = search.text.trim().toLowerCase()
        return info.pictures.map((p, i) => i).filter(i => {
            const p = info.pictures[i]
            return (!workshop || ((!stars || p.favorite) && (!kind || p.kind === kind)))
                && (!q || (p.title + " " + (p.id || "")).toLowerCase().includes(q))
        })
    }

    function remember(reset) {
        if (reset) limit = 24
        action({filter: {query: search.text, kind: kind, stars: stars, limit: limit}})
    }
    function localPath(url) {
        const s = url.toString()
        return s.startsWith("file:///") ? decodeURIComponent(s.slice(7)) : ""
    }
    function typeName(kind) {
        return kind === "scene" ? shell.tr("Scene") : kind === "web" ? shell.tr("Web") : shell.tr("Video")
    }

    FileDialog {
        id: pictureDialog
        title: gallery.shell.tr("Choose a wallpaper")
        nameFilters: [gallery.shell.tr("Pictures") + " (*.jpg *.jpeg *.png *.webp *.JPG *.JPEG *.PNG *.WEBP)"]
        onAccepted: gallery.action({picture: gallery.localPath(selectedFile)})
    }
    FileDialog {
        id: videoDialog
        title: gallery.shell.tr("Choose a video wallpaper")
        nameFilters: [gallery.shell.tr("Videos") + " (*.mp4 *.m4v *.webm *.mkv *.mov *.avi *.wmv *.mpg *.mpeg *.ogv *.MP4 *.M4V *.WEBM *.MKV *.MOV *.AVI *.WMV *.MPG *.MPEG *.OGV)"]
        onAccepted: gallery.action({video: gallery.localPath(selectedFile)})
    }
    FolderDialog {
        id: folderDialog
        title: gallery.workshop ? gallery.shell.tr("Add a Wallpaper Engine folder") : gallery.shell.tr("Add a folder of wallpapers")
        onAccepted: gallery.action({folder: gallery.localPath(selectedFolder)})
    }

    Flow {
        width: parent.width
        spacing: 6
        PanelButton {
            shell: gallery.shell
            visible: !gallery.workshop && !gallery.slides
            iconName: "list-add-symbolic"
            text: gallery.video ? shell.tr("Choose video…") : shell.tr("Add picture…")
            onClicked: gallery.video ? videoDialog.open() : pictureDialog.open()
        }
        PanelButton {
            shell: gallery.shell
            visible: !gallery.video
            text: shell.tr("Add folder…")
            iconName: "folder-new-symbolic"
            onClicked: folderDialog.open()
        }
        PanelButton {
            shell: gallery.shell
            visible: !gallery.video
            text: shell.tr("Rescan")
            iconName: "view-refresh-symbolic"
            onClicked: gallery.action({rescan: true})
        }
        PanelButton {
            shell: gallery.shell
            visible: gallery.workshop
            text: shell.tr("Browse Steam Workshop")
            iconName: "internet-web-browser-symbolic"
            onClicked: gallery.action({browse: true})
        }
    }

    SettingsField {
        id: search
        shell: gallery.shell
        visible: !gallery.video && gallery.info.pictures.length > 0
        width: parent.width
        placeholderText: gallery.workshop ? shell.tr("Search by title or Workshop ID") : shell.tr("Search pictures")
        text: gallery.initial.query || ""
        onTextEdited: gallery.remember(true)
    }
    Flow {
        visible: gallery.workshop
        width: parent.width
        spacing: 5
        Repeater {
            model: ["", "scene", "video", "web"]
            delegate: PanelButton {
                required property string modelData
                shell: gallery.shell
                underline: true
                active: gallery.kind === modelData
                text: modelData ? gallery.typeName(modelData) : shell.tr("All")
                onClicked: {
                    gallery.kind = modelData
                    gallery.remember(true)
                }
            }
        }
        PanelButton {
            shell: gallery.shell
            iconName: gallery.stars ? "starred-symbolic" : "non-starred-symbolic"
            text: shell.tr("Favorites")
            active: gallery.stars
            onClicked: {
                gallery.stars = !gallery.stars
                gallery.remember(true)
            }
        }
    }
    Text {
        visible: gallery.info.pictures.length > 0 && !gallery.video
        width: parent.width
        text: gallery.matches.length === 0 ? gallery.shell.tr("No matching wallpapers")
              : gallery.matches.length + " " + gallery.shell.tr("wallpapers")
        color: gallery.shell.dim
        font.family: "Inter"
        font.pixelSize: Math.round(12 * gallery.shell.textScale)
    }

    Flow {
        width: parent.width
        spacing: 12
        Repeater {
            model: gallery.matches.slice(0, gallery.limit)
            delegate: Column {
                id: card
                required property int modelData
                readonly property var entry: gallery.info.pictures[modelData]
                width: gallery.cardWidth
                spacing: 4
                Rectangle {
                    id: tile
                    width: parent.width
                    height: Math.max(100, Math.round(width * 0.58))
                    color: gallery.shell.alpha(gallery.shell.raised, 0.75)
                    border.width: card.entry.active || activeFocus ? 3 : 1
                    border.color: card.entry.active ? gallery.shell.accent
                                : activeFocus || choose.containsMouse ? gallery.shell.text : gallery.shell.border
                    radius: 12
                    activeFocusOnTab: !gallery.video
                    function select() {
                        if (!gallery.video) gallery.action({choose: card.modelData})
                    }
                    Keys.onSpacePressed: select()
                    Keys.onReturnPressed: select()
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: card.entry.title
                    Accessible.checked: !!card.entry.active
                    Accessible.checkable: true
                    Accessible.onPressAction: select()
                    IconImage {
                        anchors.centerIn: parent
                        visible: poster.status !== Image.Ready
                        name: card.entry.kind === "video" ? "video-x-generic-symbolic" : "preferences-desktop-wallpaper-symbolic"
                        color: gallery.shell.dim
                        width: 32
                        height: 32
                        sourceSize: Qt.size(32, 32)
                    }
                    Image {
                        id: poster
                        anchors.fill: parent
                        anchors.margins: 5
                        source: card.entry.preview || ""
                        sourceSize: Qt.size(400, 232)
                        asynchronous: true
                        fillMode: Image.PreserveAspectCrop
                    }
                    MouseArea {
                        id: choose
                        anchors.fill: parent
                        enabled: !gallery.video
                        cursorShape: Qt.PointingHandCursor
                        hoverEnabled: true
                        onClicked: tile.select()
                    }
                    Rectangle {
                        visible: gallery.workshop
                        anchors { left: parent.left; top: parent.top; margins: 9 }
                        width: Math.min(parent.width - 18, typeLabel.implicitWidth + 12)
                        height: typeLabel.implicitHeight + 7
                        radius: 6
                        color: gallery.shell.alpha(gallery.shell.bg, 0.92)
                        Text {
                            id: typeLabel
                            anchors.centerIn: parent
                            width: parent.width - 12
                            text: gallery.typeName(card.entry.kind) + (card.entry.still ? " · " + gallery.shell.tr("Preview only") : "")
                            color: gallery.shell.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * gallery.shell.textScale)
                            elide: Text.ElideRight
                        }
                    }
                    Row {
                        anchors { right: parent.right; bottom: parent.bottom; margins: 9 }
                        spacing: 5
                        CardAction {
                            visible: gallery.workshop
                            name: card.entry.favorite ? gallery.shell.tr("Remove from favorites") : gallery.shell.tr("Add to favorites")
                            icon: card.entry.favorite ? "starred-symbolic" : "non-starred-symbolic"
                            onClicked: gallery.action({favorite: card.modelData})
                        }
                        CardAction {
                            name: gallery.shell.tr("Open containing folder")
                            icon: "folder-open-symbolic"
                            onClicked: gallery.action({openFolder: card.modelData})
                        }
                    }
                }
                Text {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    text: card.entry.title
                    textFormat: Text.PlainText
                    color: card.entry.active ? gallery.shell.accent : gallery.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * gallery.shell.textScale)
                    font.weight: card.entry.active ? Font.DemiBold : Font.Normal
                    elide: Text.ElideRight
                }
            }
        }
    }
    PanelButton {
        visible: gallery.matches.length > gallery.limit
        shell: gallery.shell
        text: shell.tr("Show more")
        iconName: "list-add-symbolic"
        onClicked: {
            gallery.limit += 24
            gallery.remember(false)
        }
    }
    component CardAction: Rectangle {
        id: actionButton
        required property string name
        required property string icon
        signal clicked()
        width: 28
        height: 28
        radius: 8
        activeFocusOnTab: true
        color: click.containsMouse || activeFocus ? gallery.shell.accent : gallery.shell.alpha(gallery.shell.bg, 0.9)
        IconImage {
            anchors.centerIn: parent
            width: 16
            height: 16
            sourceSize: Qt.size(16, 16)
            name: actionButton.icon
            color: click.containsMouse || actionButton.activeFocus ? gallery.shell.accentInk : gallery.shell.text
        }
        MouseArea {
            id: click
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: actionButton.clicked()
        }
        Keys.onSpacePressed: clicked()
        Keys.onReturnPressed: clicked()
        Accessible.role: Accessible.Button
        Accessible.name: name
        Accessible.onPressAction: clicked()
    }
}
