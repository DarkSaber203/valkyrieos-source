import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

PanelWindow {
    id: launcher
    required property var shellRoot

    anchors {
        top: true
    }
    margins {
        top: 140
    }
    implicitWidth: 560
    implicitHeight: 420
    color: "transparent"
    WlrLayershell.keyboardFocus: launcher.visible ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None

    property var allItems: []
    property var filteredItems: []
    property int selectedIndex: 0

    function refresh() {
        appProc.running = true
        searchField.text = ""
        searchField.forceActiveFocus()
        selectedIndex = 0
    }

    function updateFilter() {
        const q = searchField.text.trim().toLowerCase()
        if (!q) {
            filteredItems = allItems.slice(0, 12)
        } else {
            filteredItems = allItems.filter(it => it.name.toLowerCase().includes(q)).slice(0, 12)
        }
        selectedIndex = 0
    }

    function launchSelected() {
        if (filteredItems.length > 0 && selectedIndex < filteredItems.length) {
            shellRoot.launchApp(filteredItems[selectedIndex].cmd)
            shellRoot.launcherVisible = false
        }
    }

    onVisibleChanged: {
        if (visible) refresh()
    }

    Process {
        id: appProc
        command: ["python3", launcher.shellRoot.shellDir + "/scripts/list-apps.py"]
        stdout: SplitParser {
            onRead: data => {
                try {
                    launcher.allItems = JSON.parse(data)
                    launcher.updateFilter()
                } catch (e) {}
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        opacity: parent.visible ? 1.0 : 0.0
        scale: parent.visible ? 1.0 : 0.95
        Behavior on opacity { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutCubic } }
        Behavior on scale { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutBack } }
        radius: 18
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.ice

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 16
            spacing: 12

            Rectangle {
                Layout.fillWidth: true
                height: 44
                radius: 10
                color: Theme.fjord
                border.width: 1
                border.color: Theme.frostBorder

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 12
                    anchors.rightMargin: 12
                    spacing: 10

                    Text {
                        text: "ᚹ"
                        color: Theme.ice
                        font.pixelSize: 16
                        font.bold: true
                    }

                    TextField {
                        id: searchField
                        Layout.fillWidth: true
                        placeholderText: "Search apps or Steam games..."
                        placeholderTextColor: Theme.slateText
                        color: Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 14
                        background: Item {}
                        onTextChanged: launcher.updateFilter()
                        Keys.onEscapePressed: launcher.shellRoot.launcherVisible = false
                        Keys.onReturnPressed: launcher.launchSelected()
                        Keys.onDownPressed: launcher.selectedIndex = Math.min(launcher.filteredItems.length - 1, launcher.selectedIndex + 1)
                        Keys.onUpPressed: launcher.selectedIndex = Math.max(0, launcher.selectedIndex - 1)
                    }
                }
            }

            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 4
                model: launcher.filteredItems

                delegate: Rectangle {
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    height: 42
                    radius: 8
                    color: index === launcher.selectedIndex ? "#3388C0D0" : "transparent"
                    border.width: index === launcher.selectedIndex ? 1 : 0
                    border.color: Theme.ice

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 12
                        spacing: 10

                        Text {
                            text: modelData.type === "GAME" ? "" : ""
                            color: modelData.type === "GAME" ? Theme.amber : Theme.ice
                            font.family: Theme.fontMono
                            font.pixelSize: 15
                        }

                        Text {
                            text: modelData.name
                            color: Theme.glacier
                            font.family: Theme.fontSans
                            font.pixelSize: 13
                            font.weight: index === launcher.selectedIndex ? Font.DemiBold : Font.Normal
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                        }

                        Text {
                            text: modelData.sub
                            color: Theme.slateText
                            font.family: Theme.fontMono
                            font.pixelSize: 10
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: launcher.selectedIndex = index
                        onClicked: {
                            launcher.selectedIndex = index
                            launcher.launchSelected()
                        }
                    }
                }
            }
        }
    }
}
