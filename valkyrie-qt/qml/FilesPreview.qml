import QtQuick
import QtQuick.Controls.impl

// What a file looks like in Files: a picture shows itself, a video a frame from it (made on a
// thread when the tile shows, asked from `browser`), a folder up to four of the things inside it,
// anything else the icon of its kind. `item` is one of FilesModel's items.
Item {
    id: root
    required property var shell
    property var item: ({})
    property int size: 84
    property bool thumbnailsEnabled: true
    /// The FilesModel, to ask it for video thumbnails; null to show only what `item` has.
    property var browser: null
    /// A video thumbnail made after `item` was read.
    property string madeThumb: ""
    readonly property string thumbFile: thumbnailsEnabled ? (madeThumb !== "" ? madeThumb : (item.thumb || "")) : ""
    readonly property bool iconIsFile: typeof item.icon === "string" && (item.icon.startsWith("/") || item.icon.startsWith("file://"))

    function askThumb() {
        madeThumb = ""
        if (thumbnailsEnabled && browser && item.videoPreview && item.path)
            browser.wantThumb(item.path)
    }
    onItemChanged: askThumb()
    Component.onCompleted: askThumb()
    Connections {
        target: root.browser
        enabled: !!root.browser && !!root.item.video
        function onThumbReady(path, file) {
            if (path === root.item.path)
                root.madeThumb = file
        }
    }

    implicitWidth: size
    implicitHeight: size

    readonly property bool folderTile: !!item.dir && item.minis && item.minis.length > 0

    /// The icon size to ask the theme for: a standard one at least `px` big, drawn smaller. An
    /// odd size lets Qt pick a doubled small icon instead (Breeze's 24@2x folder, a white
    /// outline, for 54 px rather than its blue 64 px folder).
    function themeSize(px) {
        for (const s of [32, 48, 64, 96, 128, 256])
            if (s >= px)
                return s
        return 256
    }

    // A picture.
    Image {
        id: picture
        anchors.fill: parent
        visible: root.thumbFile !== "" && status === Image.Ready
        source: root.thumbFile !== "" ? "file://" + encodeURI(root.thumbFile).replace(/#/g, "%23").replace(/\?/g, "%3F") : ""
        sourceSize: Qt.size(root.size * 2, root.size * 2)
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        cache: true
        smooth: true
    }

    // Desktop launchers can point at icons outside Qt's current theme lookup path. Files resolves
    // those names to their actual image file so launcher tiles show the app's own artwork.
    Image {
        id: iconPicture
        anchors.fill: parent
        visible: !root.thumbFile && !root.folderTile && root.iconIsFile && status === Image.Ready
        source: !root.iconIsFile ? "" : root.item.icon.startsWith("/")
            ? "file://" + encodeURI(root.item.icon).replace(/#/g, "%23").replace(/\?/g, "%3F")
            : root.item.icon
        sourceSize: Qt.size(root.size * 2, root.size * 2)
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        smooth: true
    }

    // A folder with things in it.
    Rectangle {
        anchors.fill: parent
        visible: root.folderTile
        radius: 14
        color: root.shell.alpha(root.shell.raised, 0.8)
        border.width: 1
        border.color: root.shell.alpha(root.shell.border, 0.6)
        Grid {
            anchors.centerIn: parent
            columns: 2
            spacing: 4
            Repeater {
                model: root.folderTile ? root.item.minis : []
                delegate: Item {
                    id: mini
                    required property var modelData
                    readonly property int cell: Math.floor((root.size - 20) / 2)
                    width: cell
                    height: cell
                    Image {
                        id: miniPicture
                        anchors.fill: parent
                        visible: root.thumbnailsEnabled && !!mini.modelData.thumb && status === Image.Ready
                        source: mini.modelData.thumb ? "file://" + encodeURI(mini.modelData.thumb).replace(/#/g, "%23").replace(/\?/g, "%3F") : ""
                        sourceSize: Qt.size(mini.cell * 2, mini.cell * 2)
                        fillMode: Image.PreserveAspectCrop
                        asynchronous: true
                    }
                    IconImage {
                        anchors.fill: parent
                        visible: !miniPicture.visible
                        name: mini.modelData.icon || "text-x-generic"
                        sourceSize: Qt.size(root.themeSize(mini.cell), root.themeSize(mini.cell))
                    }
                    Text {
                        visible: !!mini.modelData.video && miniPicture.visible
                        anchors.centerIn: parent
                        text: "▶"
                        color: "white"
                        style: Text.Outline
                        styleColor: Qt.rgba(0, 0, 0, 0.6)
                        font.pixelSize: Math.max(8, mini.cell * 0.4)
                    }
                }
            }
        }
    }

    // Anything else.
    IconImage {
        anchors.fill: parent
        visible: !picture.visible && !root.folderTile && !iconPicture.visible
        name: root.iconIsFile ? "application-x-executable" : (root.item.icon || "text-x-generic")
        sourceSize: Qt.size(root.themeSize(root.size), root.themeSize(root.size))
    }

    // A video: a play mark over its picture or icon.
    Rectangle {
        visible: !!root.item.video
        anchors.centerIn: picture.visible ? picture : parent
        width: Math.max(18, root.size * 0.32)
        height: width
        radius: width / 2
        color: Qt.rgba(0, 0, 0, 0.55)
        border.width: 1
        border.color: Qt.rgba(1, 1, 1, 0.55)
        Canvas {
            anchors.fill: parent
            onPaint: {
                const c = getContext("2d")
                c.reset()
                c.fillStyle = "white"
                c.beginPath()
                c.moveTo(width * 0.40, height * 0.30)
                c.lineTo(width * 0.72, height * 0.50)
                c.lineTo(width * 0.40, height * 0.70)
                c.closePath()
                c.fill()
            }
        }
    }

    // A link points somewhere else.
    IconImage {
        visible: !!root.item.link
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        width: Math.max(14, root.size / 5)
        height: width
        name: "emblem-symbolic-link"
        sourceSize: Qt.size(width, height)
    }
}
