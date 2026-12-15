pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import org.kde.layershell as LayerShell
import Valkyrie

// xdg-desktop-portal-wlr's chooser contract: receive source labels, print the selected label,
// and print nothing when the request is cancelled. It supplies no thumbnails or cursor controls.
Window {
    id: win
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    LayerShell.Window.scope: "valkyrie-screencast-picker"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

    Shell { id: look }
    ScreencastPickerModel { id: picker }
    readonly property var allSources: JSON.parse(picker.sources || "[]")
    readonly property string query: search.text.trim().toLocaleLowerCase()
    readonly property var visibleSources: allSources.filter(source =>
        query === "" || source.label.toLocaleLowerCase().includes(query)
    )

    function cancel() { Qt.quit() }
    function share(index) {
        if (index < 0 || index >= visibleSources.length)
            return
        picker.choose(visibleSources[index].index)
        Qt.quit()
    }
    function shareSelected() {
        if (sourceList.currentIndex < 0 && visibleSources.length > 0)
            sourceList.currentIndex = 0
        share(sourceList.currentIndex)
    }

    Shortcut { sequence: "Escape"; onActivated: win.cancel() }

    Rectangle {
        anchors.fill: parent
        color: look.alpha("#080B12", 0.56)
    }

    Rectangle {
        id: panel
        anchors.centerIn: parent
        width: Math.min(620, parent.width - 36)
        height: Math.min(610, parent.height - 36)
        radius: 22
        color: look.alpha(look.panel, 0.96)
        border.width: 1
        border.color: look.alpha(look.accent, 0.45)

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 22
            spacing: 14

            RowLayout {
                Layout.fillWidth: true
                spacing: 14
                Rectangle {
                    Layout.preferredWidth: 48
                    Layout.preferredHeight: 48
                    radius: 16
                    color: look.alpha(look.accent, 0.18)
                    Text {
                        anchors.centerIn: parent
                        text: "◉"
                        color: look.accent
                        font.pixelSize: 26
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 3
                    Text {
                        Layout.fillWidth: true
                        text: picker.title
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(20 * look.textScale)
                        font.weight: Font.DemiBold
                    }
                    Text {
                        Layout.fillWidth: true
                        text: picker.subtitle
                        color: look.alpha(look.text, 0.72)
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * look.textScale)
                        wrapMode: Text.WordWrap
                    }
                }
            }

            TextField {
                id: search
                Layout.fillWidth: true
                Layout.preferredHeight: 42
                placeholderText: look.tr("Search screens and windows")
                color: look.text
                selectedTextColor: look.text
                selectionColor: look.alpha(look.accent, 0.45)
                leftPadding: 14
                rightPadding: 14
                background: Rectangle {
                    radius: 12
                    color: look.alpha(look.bg, 0.72)
                    border.width: search.activeFocus ? 2 : 1
                    border.color: search.activeFocus ? look.accent : look.alpha(look.border, 0.8)
                }
                onTextChanged: sourceList.currentIndex = win.visibleSources.length > 0 ? 0 : -1
                onAccepted: win.shareSelected()
                Keys.onPressed: event => {
                    if ((event.key === Qt.Key_Down || event.key === Qt.Key_Up) && win.visibleSources.length > 0) {
                        sourceList.currentIndex = event.key === Qt.Key_Down
                            ? (sourceList.currentIndex + 1) % win.visibleSources.length
                            : (sourceList.currentIndex - 1 + win.visibleSources.length) % win.visibleSources.length
                        sourceList.forceActiveFocus()
                        event.accepted = true
                    }
                }
                Component.onCompleted: forceActiveFocus()
            }

            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Rectangle {
                    anchors.fill: parent
                    radius: 14
                    color: look.alpha(look.bg, 0.52)
                    border.width: 1
                    border.color: look.alpha(look.border, 0.55)
                }
                ListView {
                    id: sourceList
                    anchors.fill: parent
                    anchors.margins: 8
                    clip: true
                    spacing: 6
                    model: win.visibleSources
                    currentIndex: win.visibleSources.length > 0 ? 0 : -1
                    boundsBehavior: Flickable.StopAtBounds
                    Keys.onReturnPressed: win.shareSelected()
                    Keys.onEnterPressed: win.shareSelected()
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    delegate: Button {
                        id: sourceButton
                        required property var modelData
                        required property int index
                        width: sourceList.width - 6
                        height: 64
                        focusPolicy: Qt.StrongFocus
                        Accessible.name: modelData.kind === "monitor"
                            ? look.tr("Screen") + ": " + modelData.label
                            : modelData.kind === "window"
                                ? look.tr("Application window") + ": " + modelData.label
                                : modelData.label
                        background: Rectangle {
                            radius: 12
                            color: sourceButton.activeFocus || sourceList.currentIndex === sourceButton.index
                                ? look.alpha(look.accent, sourceButton.hovered ? 0.24 : 0.16)
                                : sourceButton.hovered ? look.alpha(look.raised, 0.82) : look.alpha(look.raised, 0.42)
                            border.width: sourceButton.activeFocus || sourceList.currentIndex === sourceButton.index ? 1 : 0
                            border.color: look.alpha(look.accent, 0.7)
                        }
                        contentItem: RowLayout {
                            spacing: 12
                            Rectangle {
                                Layout.preferredWidth: 36
                                Layout.preferredHeight: 36
                                radius: 12
                                color: look.alpha(look.accent, 0.15)
                                Text {
                                    anchors.centerIn: parent
                                    text: sourceButton.modelData.kind === "monitor" ? "▣" : "▱"
                                    color: look.accent
                                    font.pixelSize: 20
                                }
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                Text {
                                    Layout.fillWidth: true
                                    text: sourceButton.modelData.label
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(13 * look.textScale)
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                                Text {
                                    text: sourceButton.modelData.kind === "monitor"
                                        ? look.tr("Entire screen")
                                        : sourceButton.modelData.kind === "window"
                                            ? look.tr("Application window") : look.tr("Share source")
                                    color: look.alpha(look.text, 0.68)
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(11 * look.textScale)
                                }
                            }
                            Text {
                                text: "↵"
                                visible: sourceList.currentIndex === sourceButton.index
                                color: look.accent
                                font.pixelSize: 18
                            }
                        }
                        onClicked: win.share(index)
                        onFocusChanged: if (activeFocus) sourceList.currentIndex = index
                    }
                }

                Text {
                    anchors.centerIn: parent
                    width: parent.width - 32
                    visible: win.visibleSources.length === 0
                    text: picker.emptyLabel
                    color: look.alpha(look.text, 0.72)
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Text {
                    Layout.fillWidth: true
                    text: look.tr("↑ ↓ to choose · Enter to share · Esc to cancel")
                    color: look.alpha(look.text, 0.6)
                    font.family: "Inter"
                    font.pixelSize: Math.round(10 * look.textScale)
                }
                Button {
                    id: cancelButton
                    text: picker.cancelLabel
                    onClicked: win.cancel()
                    contentItem: Text {
                        text: cancelButton.text
                        color: look.text
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * look.textScale)
                    }
                    background: Rectangle {
                        implicitWidth: 92
                        implicitHeight: 38
                        radius: 12
                        color: look.alpha(look.raised, 0.68)
                        border.width: 1
                        border.color: look.alpha(look.border, 0.75)
                    }
                }
                Button {
                    id: shareButton
                    text: picker.shareLabel
                    enabled: win.visibleSources.length > 0
                    onClicked: win.shareSelected()
                    contentItem: Text {
                        text: shareButton.text
                        color: look.text
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * look.textScale)
                        font.weight: Font.DemiBold
                    }
                    background: Rectangle {
                        implicitWidth: 110
                        implicitHeight: 38
                        radius: 12
                        color: parent.enabled ? look.alpha(look.accent, 0.82) : look.alpha(look.raised, 0.35)
                    }
                }
            }
        }
    }

}
