import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Notes (full window) and Quick note (--quick): plain-text/Markdown files in Documents/Notes.
Window {
    id: win

    readonly property bool maximized: visibility === Window.Maximized

    title: tr(notes.quickMode ? "Quick note" : "Notes")
    width: notes.quickMode ? 460 : 900
    height: notes.quickMode ? 320 : 620
    minimumWidth: notes.quickMode ? 340 : 580
    minimumHeight: notes.quickMode ? 220 : 400
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    NotesModel {
        id: notes
        onClosingChanged: if (closing) win.close()
        onLoadSeqChanged: {
            win.loading = true
            editor.text = notes.editorText
            win.loading = false
            saveTimer.stop()
            if (!notes.previewing)
                editor.forceActiveFocus()
        }
    }

    property bool loading: false
    readonly property var noteList: JSON.parse(notes.notesJson || "[]")

    function tr(t) { return look.tr(t) }

    Component.onCompleted: {
        win.loading = true
        editor.text = notes.editorText
        win.loading = false
        editor.forceActiveFocus()
    }

    onClosing: {
        saveTimer.stop()
        notes.saveText(editor.text, true)
    }

    Timer {
        id: saveTimer
        interval: 700
        repeat: false
        onTriggered: notes.saveText(editor.text, false)
    }

    Timer {
        interval: 2000
        running: !notes.quickMode
        repeat: true
        onTriggered: notes.pollFolder(saveTimer.running)
    }

    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }

    // Full-mode shortcuts
    Shortcut { sequence: "Ctrl+N"; enabled: !notes.quickMode; onActivated: notes.newNote() }
    Shortcut {
        sequence: "Ctrl+F"
        enabled: !notes.quickMode
        onActivated: {
            searchInput.forceActiveFocus()
            searchInput.selectAll()
        }
    }
    Shortcut { sequence: "Ctrl+S"; enabled: !notes.quickMode; onActivated: { saveTimer.stop(); notes.saveText(editor.text, false) } }
    Shortcut { sequence: "Ctrl+D"; enabled: !notes.quickMode; onActivated: notes.togglePin() }
    Shortcut { sequence: "Ctrl+P"; enabled: !notes.quickMode; onActivated: notes.togglePreview(editor.text, look.accent) }

    // Quick-mode shortcuts: Esc or Ctrl+Enter saves & closes.
    Shortcut { sequence: "Escape"; enabled: notes.quickMode; onActivated: win.close() }
    Shortcut { sequence: "Ctrl+Return"; enabled: notes.quickMode; onActivated: win.close() }
    Shortcut { sequence: "Ctrl+Enter"; enabled: notes.quickMode; onActivated: win.close() }

    component FlatIconBtn: Rectangle {
        id: btn
        property string iconName: ""
        property string tip: ""
        property bool active: false
        signal clicked()

        implicitWidth: 34
        implicitHeight: 34
        radius: 10
        color: active ? look.alpha(look.accent, 0.28)
            : bArea.containsMouse ? look.alpha(look.accent, 0.16) : "transparent"
        border.width: active ? 1 : 0
        border.color: look.alpha(look.accent, 0.55)

        IconImage {
            anchors.centerIn: parent
            name: btn.iconName
            width: 18; height: 18
            sourceSize: Qt.size(18, 18)
            color: btn.active ? look.accent : look.text
        }
        MouseArea {
            id: bArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: btn.clicked()
        }
        ToolTip.visible: btn.tip !== "" && bArea.containsMouse
        ToolTip.text: btn.tip
        ToolTip.delay: 500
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
                title: win.tr(notes.quickMode ? "Quick note" : "Notes")
                iconName: "accessories-text-editor-symbolic"
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // ---- Sidebar (full mode only)
                Rectangle {
                    visible: !notes.quickMode
                    Layout.preferredWidth: 280
                    Layout.fillHeight: true
                    color: look.alpha(look.panel, 0.72)

                    Rectangle {
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        width: 1
                        color: look.border
                    }

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 10

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            TextField {
                                id: searchInput
                                Layout.fillWidth: true
                                placeholderText: win.tr("Search…")
                                placeholderTextColor: look.dim
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                leftPadding: 10; rightPadding: 10; topPadding: 7; bottomPadding: 7
                                background: Rectangle {
                                    radius: 10
                                    color: look.bg
                                    border.width: 1
                                    border.color: searchInput.activeFocus ? look.accent : look.border
                                }
                                onTextChanged: notes.setQuery(text)
                            }
                            FlatIconBtn {
                                iconName: "list-add-symbolic"
                                tip: win.tr("New note")
                                onClicked: notes.newNote()
                            }
                        }

                        ListView {
                            id: listView
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            spacing: 4
                            model: win.noteList
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                            delegate: Rectangle {
                                id: noteRow
                                required property var modelData
                                readonly property bool selected: notes.currentPath === modelData.path
                                width: listView.width - 4
                                height: 58
                                radius: 10
                                color: selected ? look.alpha(look.accent, 0.24)
                                    : nArea.containsMouse ? look.alpha(look.raised, 0.75) : "transparent"

                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    anchors.topMargin: 7
                                    anchors.bottomMargin: 7
                                    spacing: 2
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 6
                                        IconImage {
                                            visible: noteRow.modelData.pinned
                                            name: "view-pin-symbolic"
                                            Layout.preferredWidth: 13
                                            Layout.preferredHeight: 13
                                            sourceSize: Qt.size(13, 13)
                                            color: look.accent
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: noteRow.modelData.title
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(13 * look.textScale)
                                            font.weight: Font.DemiBold
                                            elide: Text.ElideRight
                                        }
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: noteRow.modelData.snippet
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12 * look.textScale)
                                        elide: Text.ElideRight
                                        visible: text !== ""
                                    }
                                }
                                MouseArea {
                                    id: nArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: notes.openNote(noteRow.modelData.path)
                                }
                            }
                        }
                    }
                }

                // ---- Editor / Preview pane
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 0

                    // Plain text editor
                    Flickable {
                        id: editorScroll
                        visible: !notes.previewing
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        contentWidth: width
                        contentHeight: Math.max(height, editor.implicitHeight + 24)
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        TextArea {
                            id: editor
                            width: editorScroll.width
                            height: Math.max(editorScroll.height, implicitHeight)
                            wrapMode: TextArea.Wrap
                            color: look.text
                            selectionColor: look.alpha(look.accent, 0.45)
                            selectedTextColor: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(14 * look.textScale)
                            leftPadding: 18
                            rightPadding: 18
                            topPadding: 14
                            bottomPadding: 14
                            background: null
                            onTextChanged: {
                                if (!win.loading) {
                                    saveTimer.restart()
                                }
                            }
                        }
                    }

                    // Markdown preview
                    Flickable {
                        id: previewScroll
                        visible: notes.previewing
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        contentWidth: width
                        contentHeight: Math.max(height, previewView.implicitHeight + 24)
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        TextEdit {
                            id: previewView
                            width: previewScroll.width
                            readOnly: true
                            selectByMouse: true
                            wrapMode: TextEdit.Wrap
                            textFormat: TextEdit.RichText
                            text: notes.previewHtml
                            color: look.text
                            selectionColor: look.alpha(look.accent, 0.45)
                            font.family: "Inter"
                            font.pixelSize: Math.round(14 * look.textScale)
                            leftPadding: 18
                            rightPadding: 18
                            topPadding: 14
                            bottomPadding: 14
                            onLinkActivated: (link) => notes.openLink(link)
                            MouseArea {
                                anchors.fill: parent
                                acceptedButtons: Qt.NoButton
                                cursorShape: previewView.hoveredLink !== "" ? Qt.PointingHandCursor : Qt.IBeamCursor
                            }
                        }
                    }

                    // Bottom bar (full mode) or hint (quick mode)
                    RowLayout {
                        visible: !notes.quickMode
                        Layout.fillWidth: true
                        Layout.leftMargin: 12
                        Layout.rightMargin: 12
                        Layout.bottomMargin: 8
                        spacing: 6

                        Item { Layout.fillWidth: true }
                        FlatIconBtn {
                            iconName: "view-reveal-symbolic"
                            tip: win.tr("Preview (Ctrl+P)")
                            active: notes.previewing
                            onClicked: notes.togglePreview(editor.text, look.accent)
                        }
                        FlatIconBtn {
                            iconName: "view-pin-symbolic"
                            tip: win.tr("Pin to the top")
                            active: notes.currentPinned
                            onClicked: notes.togglePin()
                        }
                        FlatIconBtn {
                            iconName: "user-trash-symbolic"
                            tip: win.tr("Move to trash")
                            onClicked: notes.trashCurrent()
                        }
                    }

                    Text {
                        visible: notes.quickMode
                        Layout.fillWidth: true
                        Layout.leftMargin: 18
                        Layout.bottomMargin: 12
                        text: win.tr("Esc saves the note and closes.")
                        color: look.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * look.textScale)
                    }
                }
            }
        }
    }

    ResizeHandles { window: win }
}
