import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Archives: list and unpack (`valkyrie-archive FILE`), unpack right away (`--extract FILE...`),
// or pack into a new archive (`--compress PATH...`).
Window {
    id: win

    readonly property bool maximized: visibility === Window.Maximized
    readonly property var entryList: JSON.parse(archive.entries || "[]")
    readonly property var formatList: JSON.parse(archive.formats || "[]")

    title: archive.title ? (archive.title + " — Fafnir") : ("Fafnir — " + tr("Archives"))
    width: 520
    height: archive.mode === "open" ? 440 : 250
    minimumWidth: 380
    minimumHeight: 220
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    ArchiveModel {
        id: archive
        onClosingChanged: if (closing) win.close()
    }

    function tr(text) { return look.tr(text) }

    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }
    Shortcut { sequence: "Escape"; onActivated: win.close() }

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
                title: archive.title
                iconName: "org.valkyrieos.Archive"
            }

            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.leftMargin: 18
                Layout.rightMargin: 18
                Layout.topMargin: 8
                Layout.bottomMargin: 16
                spacing: 10

                // Status / item count / error text
                Text {
                    Layout.fillWidth: true
                    text: archive.status
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    wrapMode: Text.WordWrap
                }

                // ---- Open mode: archive contents list
                Rectangle {
                    visible: archive.mode === "open"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    radius: 10
                    color: look.alpha(look.raised, 0.5)
                    border.width: 1
                    border.color: look.alpha(look.border, 0.8)
                    clip: true

                    ListView {
                        id: listView
                        anchors.fill: parent
                        anchors.margins: 8
                        clip: true
                        model: win.entryList
                        spacing: 4
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        delegate: Text {
                            required property string modelData
                            width: listView.width - 8
                            text: modelData
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                            elide: Text.ElideMiddle
                        }

                        footer: Text {
                            visible: archive.moreCount > 0
                            topPadding: 4
                            text: "… " + archive.moreCount + " " + win.tr("more")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }
                    }
                }

                // ---- Extract mode: indeterminate / completed progress bar
                Item {
                    visible: archive.mode === "extract"
                    Layout.fillWidth: true
                    Layout.fillHeight: true

                    Rectangle {
                        id: track
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        height: 8
                        radius: 4
                        color: look.alpha(look.raised, 0.9)
                        clip: true

                        Rectangle {
                            id: fillBar
                            height: parent.height
                            radius: 4
                            color: look.accent
                            width: archive.done ? parent.width : parent.width * 0.35
                            x: archive.done ? 0 : pulsePos * (parent.width - width)

                            property real pulsePos: 0
                            SequentialAnimation on pulsePos {
                                running: archive.mode === "extract" && archive.busy
                                loops: Animation.Infinite
                                NumberAnimation { from: 0; to: 1; duration: 700; easing.type: Easing.InOutQuad }
                                NumberAnimation { from: 1; to: 0; duration: 700; easing.type: Easing.InOutQuad }
                            }
                        }
                    }
                }

                // ---- Compress mode: format picker + archive name field
                ColumnLayout {
                    visible: archive.mode === "compress"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 10

                    ComboBox {
                        id: formatBox
                        Layout.fillWidth: true
                        implicitHeight: 36
                        model: win.formatList
                        enabled: !archive.busy
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * look.textScale)
                        background: Rectangle {
                            radius: 10
                            color: look.alpha(look.raised, formatBox.hovered ? 1 : 0.85)
                            border.width: formatBox.activeFocus ? 2 : 1
                            border.color: formatBox.activeFocus ? look.accent : look.border
                        }
                        contentItem: Text {
                            leftPadding: 12
                            text: formatBox.displayText
                            color: look.text
                            font: formatBox.font
                            verticalAlignment: Text.AlignVCenter
                        }
                        indicator: IconImage {
                            x: formatBox.width - width - 10
                            anchors.verticalCenter: parent.verticalCenter
                            name: "pan-down-symbolic"
                            width: 16; height: 16
                            sourceSize: Qt.size(16, 16)
                            color: look.dim
                        }
                        delegate: ItemDelegate {
                            id: option
                            required property string modelData
                            required property int index
                            width: formatBox.width
                            height: 32
                            highlighted: formatBox.highlightedIndex === index
                            contentItem: Text {
                                text: option.modelData
                                color: look.text
                                font.family: formatBox.font.family
                                font.pixelSize: formatBox.font.pixelSize
                                verticalAlignment: Text.AlignVCenter
                            }
                            background: Rectangle {
                                radius: 8
                                color: option.highlighted ? look.alpha(look.accent, 0.22) : "transparent"
                            }
                        }
                        popup: Popup {
                            y: formatBox.height + 4
                            width: formatBox.width
                            implicitHeight: contentItem.implicitHeight + 12
                            padding: 6
                            contentItem: ListView {
                                implicitHeight: contentHeight
                                model: formatBox.popup.visible ? formatBox.delegateModel : null
                                interactive: false
                            }
                            background: Rectangle {
                                radius: 12
                                color: look.panel
                                border.width: 1
                                border.color: look.border
                            }
                        }
                    }

                    SettingsField {
                        id: nameField
                        Layout.fillWidth: true
                        shell: look
                        text: archive.initialName
                        enabled: !archive.busy
                        placeholderText: win.tr("Archive name")
                        onAccepted: archive.pack(formatBox.currentIndex, nameField.text)
                        Component.onCompleted: {
                            if (archive.mode === "compress") {
                                forceActiveFocus()
                                selectAll()
                            }
                        }
                    }

                    Item { Layout.fillHeight: true }
                }

                // ---- Bottom action buttons
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    Item { Layout.fillWidth: true }

                    StoreButton {
                        visible: archive.mode === "extract" && archive.openTarget !== ""
                        shell: look
                        text: win.tr("Show in Files")
                        onClicked: archive.showInFiles()
                    }

                    StoreButton {
                        shell: look
                        text: archive.mode === "compress" ? win.tr("Cancel") : win.tr("Close")
                        onClicked: win.close()
                    }

                    StoreButton {
                        visible: archive.mode === "open"
                        shell: look
                        primary: true
                        busy: !archive.ready || archive.busy
                        text: win.tr("Unpack here")
                        onClicked: archive.unpack()
                    }

                    StoreButton {
                        visible: archive.mode === "compress"
                        shell: look
                        primary: true
                        busy: archive.busy
                        text: win.tr("Compress")
                        onClicked: archive.pack(formatBox.currentIndex, nameField.text)
                    }
                }
            }
        }
    }

    ResizeHandles { window: win }
}
