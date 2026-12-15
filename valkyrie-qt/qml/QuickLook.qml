import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import QtMultimedia
import org.kde.layershell as LayerShell
import Valkyrie

// Quick Look: fast preview of the files picked in Files. Space, Escape or Q closes; Enter opens
// the file for real; Left and Right step through several files.
Window {
    id: win
    color: "transparent"
    visible: true

    LayerShell.Window.scope: "valkyrie-quicklook"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

    Shell { id: look }
    QuickLookModel {
        id: preview
        onClosingChanged: if (closing) win.close()
        onKindChanged: Qt.callLater(win.syncMedia)
        onSourceChanged: Qt.callLater(win.syncMedia)
    }

    function tr(text) { return look.tr(text) }

    readonly property bool isMedia: preview.kind === "video" || preview.kind === "audio"
    readonly property var folderData: JSON.parse(preview.entries || "{}")
    readonly property var folderItems: folderData.items || []
    readonly property int folderMore: folderData.more || 0
    readonly property int screenScale: Math.max(1, Math.round(Screen.devicePixelRatio || 1))

    property bool shown: false
    property bool leaving: false
    property bool started: false
    onFrameSwapped: {
        if (!started) {
            started = true
            preview.start(win.height, win.screenScale)
        }
        if (!shown && !leaving)
            shown = true
    }

    function syncMedia() {
        if (leaving)
            return
        const media = preview.kind === "video" || preview.kind === "audio"
        if (media && preview.source !== "") {
            if (player.source.toString() !== preview.source) {
                player.stop()
                player.source = Qt.url(preview.source)
                player.play()
            }
        } else {
            player.stop()
            player.source = Qt.url("")
        }
    }

    function close() {
        if (leaving)
            return
        leaving = true
        shown = false
        player.stop()
        player.source = Qt.url("")
        quitting.start()
    }

    function openAndClose() {
        preview.openCurrent()
        win.close()
    }

    function formatTime(ms) {
        const total = Math.max(0, Math.floor(ms / 1000))
        const m = Math.floor(total / 60)
        const s = total % 60
        return m + ":" + (s < 10 ? "0" + s : s)
    }

    Timer {
        id: quitting
        interval: 170
        onTriggered: {
            preview.cleanup()
            Qt.quit()
        }
    }

    MediaPlayer {
        id: player
        audioOutput: AudioOutput { id: audioOut }
        videoOutput: videoOut
    }

    Shortcut { sequence: "Space"; onActivated: win.close() }
    Shortcut { sequence: "Escape"; onActivated: win.close() }
    Shortcut { sequence: "Q"; onActivated: win.close() }
    Shortcut { sequence: "Left"; onActivated: preview.step(-1, win.height, win.screenScale) }
    Shortcut { sequence: "Up"; onActivated: preview.step(-1, win.height, win.screenScale) }
    Shortcut { sequence: "Right"; onActivated: preview.step(1, win.height, win.screenScale) }
    Shortcut { sequence: "Down"; onActivated: preview.step(1, win.height, win.screenScale) }
    Shortcut { sequence: "Return"; onActivated: win.openAndClose() }
    Shortcut { sequence: "Enter"; onActivated: win.openAndClose() }

    // Dimmed screen behind the panel; clicking outside closes.
    Rectangle {
        anchors.fill: parent
        color: "#8C05060A"
        opacity: win.shown ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 170 : 200 } }
        MouseArea { anchors.fill: parent; onClicked: win.close() }
    }

    Rectangle {
        id: panel
        width: Math.min(780, Math.max(360, win.width - 64))
        height: Math.min(540, Math.max(320, win.height - 64))
        anchors.centerIn: parent
        radius: 18
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
        scale: win.shown ? 1 : 0.92
        opacity: win.shown ? 1 : 0
        Behavior on scale {
            NumberAnimation { duration: win.leaving ? 170 : 220; easing.type: win.leaving ? Easing.InCubic : Easing.OutCubic }
        }
        Behavior on opacity { NumberAnimation { duration: win.leaving ? 170 : 160 } }

        // Keep clicks on the panel from closing it.
        MouseArea { anchors.fill: parent }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 16
            spacing: 10

            // Header: title, position (when multiple), Open button, Close button.
            RowLayout {
                Layout.fillWidth: true
                spacing: 10

                Text {
                    Layout.fillWidth: true
                    text: preview.title
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(16 * look.textScale)
                    font.weight: Font.Bold
                    elide: Text.ElideMiddle
                }

                Text {
                    visible: preview.position !== ""
                    text: preview.position
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * look.textScale)
                }

                StoreButton {
                    shell: look
                    text: win.tr("Open")
                    onClicked: win.openAndClose()
                }

                Rectangle {
                    Layout.preferredWidth: 28
                    Layout.preferredHeight: 28
                    radius: 14
                    color: closeArea.containsMouse ? "#BF616A" : "transparent"
                    scale: closeArea.pressed ? 0.94 : closeArea.containsMouse ? 1.12 : 1
                    Behavior on scale { NumberAnimation { duration: 120 } }
                    IconImage {
                        anchors.centerIn: parent
                        name: "window-close-symbolic"
                        width: 16; height: 16
                        sourceSize: Qt.size(16, 16)
                        color: closeArea.containsMouse ? "#ECEFF4" : look.text
                    }
                    MouseArea {
                        id: closeArea
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: win.close()
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: win.tr("Close")
                }
            }

            // Stage: image, text, folder, video/audio, or icon + message.
            Rectangle {
                id: stage
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 12
                color: look.panel
                clip: true

                // Image (and rendered PDF page)
                Image {
                    anchors.fill: parent
                    anchors.margins: 8
                    visible: preview.kind === "image"
                    source: Qt.url(preview.kind === "image" ? preview.source : "")
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                    autoTransform: true
                    smooth: true
                    mipmap: true
                }

                // Text
                Flickable {
                    id: textScroll
                    anchors.fill: parent
                    visible: preview.kind === "text"
                    clip: true
                    contentWidth: width
                    contentHeight: textContent.implicitHeight + 24
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    TextEdit {
                        id: textContent
                        x: 14
                        y: 12
                        width: textScroll.width - 28
                        text: preview.text
                        readOnly: true
                        selectByMouse: true
                        activeFocusOnPress: false
                        wrapMode: TextEdit.Wrap
                        color: look.text
                        selectionColor: look.alpha(look.accent, 0.45)
                        font.family: "monospace"
                        font.pixelSize: Math.round(12 * look.textScale)
                    }
                }

                // Folder listing
                Flickable {
                    id: folderScroll
                    anchors.fill: parent
                    visible: preview.kind === "folder"
                    clip: true
                    contentWidth: width
                    contentHeight: folderCol.implicitHeight + 24
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    Column {
                        id: folderCol
                        x: 16
                        y: 12
                        width: folderScroll.width - 32
                        spacing: 6

                        Repeater {
                            model: win.folderItems
                            delegate: RowLayout {
                                required property var modelData
                                width: folderCol.width
                                spacing: 8
                                IconImage {
                                    name: modelData.dir ? "folder-symbolic" : "text-x-generic-symbolic"
                                    Layout.preferredWidth: 16; Layout.preferredHeight: 16
                                    sourceSize: Qt.size(16, 16)
                                    color: look.text
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: modelData.name
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(13 * look.textScale)
                                    elide: Text.ElideRight
                                }
                            }
                        }

                        Text {
                            visible: win.folderMore > 0
                            text: "… " + win.folderMore + " " + win.tr("more")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }

                        Text {
                            visible: win.folderItems.length === 0
                            text: win.tr("This folder is empty.")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                        }
                    }
                }

                // Video and Audio
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 8
                    visible: win.isMedia

                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true

                        VideoOutput {
                            id: videoOut
                            anchors.fill: parent
                            visible: preview.kind === "video" && player.error === MediaPlayer.NoError
                            fillMode: VideoOutput.PreserveAspectFit
                        }

                        Column {
                            anchors.centerIn: parent
                            spacing: 10
                            visible: preview.kind === "audio" || player.error !== MediaPlayer.NoError
                            IconImage {
                                anchors.horizontalCenter: parent.horizontalCenter
                                name: preview.icon || "audio-x-generic"
                                width: 96; height: 96
                                sourceSize: Qt.size(96, 96)
                            }
                            Text {
                                anchors.horizontalCenter: parent.horizontalCenter
                                visible: player.error !== MediaPlayer.NoError
                                text: player.errorString || win.tr("No preview for this file.")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                            }
                        }
                    }

                    // Minimal playback bar
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: 6
                        Layout.rightMargin: 6
                        Layout.bottomMargin: 4
                        spacing: 10
                        visible: player.error === MediaPlayer.NoError

                        Rectangle {
                            Layout.preferredWidth: 30; Layout.preferredHeight: 30; radius: 15
                            color: playArea.containsMouse ? look.alpha(look.accent, 0.2) : look.alpha(look.raised, 0.85)
                            IconImage {
                                anchors.centerIn: parent
                                name: player.playbackState === MediaPlayer.PlayingState
                                    ? "media-playback-pause-symbolic"
                                    : "media-playback-start-symbolic"
                                width: 16; height: 16
                                sourceSize: Qt.size(16, 16)
                                color: look.text
                            }
                            MouseArea {
                                id: playArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (player.playbackState === MediaPlayer.PlayingState)
                                        player.pause()
                                    else
                                        player.play()
                                }
                            }
                            Accessible.role: Accessible.Button
                            Accessible.name: player.playbackState === MediaPlayer.PlayingState ? win.tr("Pause") : win.tr("Play")
                        }

                        Text {
                            text: win.formatTime(player.position)
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * look.textScale)
                        }

                        Slider {
                            id: seekSlider
                            Layout.fillWidth: true
                            from: 0
                            to: Math.max(1, player.duration)
                            value: pressed ? value : player.position
                            enabled: player.seekable && player.duration > 0
                            onMoved: player.setPosition(Math.round(value))
                            background: Rectangle {
                                x: seekSlider.leftPadding
                                y: seekSlider.topPadding + seekSlider.availableHeight / 2 - height / 2
                                width: seekSlider.availableWidth
                                height: 4
                                radius: 2
                                color: look.border
                                Rectangle {
                                    width: seekSlider.visualPosition * parent.width
                                    height: parent.height
                                    radius: 2
                                    color: look.accent
                                }
                            }
                            handle: Rectangle {
                                x: seekSlider.leftPadding + seekSlider.visualPosition * (seekSlider.availableWidth - width)
                                y: seekSlider.topPadding + seekSlider.availableHeight / 2 - height / 2
                                width: 12; height: 12; radius: 6
                                color: look.accent
                            }
                        }

                        Text {
                            text: win.formatTime(player.duration)
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * look.textScale)
                        }

                        Rectangle {
                            Layout.preferredWidth: 30; Layout.preferredHeight: 30; radius: 15
                            color: muteArea.containsMouse ? look.alpha(look.accent, 0.2) : "transparent"
                            IconImage {
                                anchors.centerIn: parent
                                name: audioOut.muted ? "audio-volume-muted-symbolic" : "audio-volume-high-symbolic"
                                width: 16; height: 16
                                sourceSize: Qt.size(16, 16)
                                color: look.text
                            }
                            MouseArea {
                                id: muteArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: audioOut.muted = !audioOut.muted
                            }
                            Accessible.role: Accessible.Button
                            Accessible.name: audioOut.muted ? win.tr("Unmute") : win.tr("Mute")
                        }
                    }
                }

                // Other / Loading (big icon + dim message)
                Column {
                    anchors.centerIn: parent
                    spacing: 10
                    visible: preview.kind === "other" || preview.kind === "loading"
                    IconImage {
                        anchors.horizontalCenter: parent.horizontalCenter
                        name: preview.icon || "text-x-generic"
                        width: 96; height: 96
                        sourceSize: Qt.size(96, 96)
                    }
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: preview.message
                        color: look.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * look.textScale)
                    }
                }
            }

            // Details footer
            Text {
                Layout.fillWidth: true
                text: preview.info
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                elide: Text.ElideRight
            }
        }
    }
}
