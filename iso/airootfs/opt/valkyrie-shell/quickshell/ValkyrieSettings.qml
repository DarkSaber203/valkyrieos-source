import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

PanelWindow {
    id: settingsWin
    required property var shellRoot

    anchors {
        top: true
    }
    margins {
        top: 76
    }
    implicitWidth: 820
    implicitHeight: 540
    color: "transparent"

    property string activeSection: "Appearance"
    property string searchQuery: ""
    property real volume: 0.65
    property string activeWallpaper: "/usr/share/backgrounds/valkyrieos/fjord-aurora.jpg"
    property string powerProfile: "balanced"
    property string printerList: "None configured"
    property var wifiNetworks: []

    readonly property var wallpapers: [
        { name: "Fjord Aurora",   path: "/usr/share/backgrounds/valkyrieos/fjord-aurora.jpg" },
        { name: "Glacier Peaks",  path: "/usr/share/backgrounds/valkyrieos/glacier-peaks.jpg" },
        { name: "Midnight Pine",  path: "/usr/share/backgrounds/valkyrieos/midnight-pine.jpg" },
        { name: "Obsidian Waves", path: "/usr/share/backgrounds/valkyrieos/obsidian-waves.jpg" }
    ]

    readonly property var sections: [
        { id: "Appearance", icon: "", label: "Appearance & Wallpaper" },
        { id: "Display",    icon: "", label: "Display & Night Light" },
        { id: "Network",    icon: "", label: "Wi-Fi & Network" },
        { id: "Bluetooth",  icon: "", label: "Bluetooth" },
        { id: "Sound",      icon: "", label: "Sound" },
        { id: "Printers",   icon: "", label: "Printers & Scanners" },
        { id: "Power",      icon: "", label: "Power & Battery" },
        { id: "Security",   icon: "", label: "Touch ID & Security" },
        { id: "Gaming",     icon: "", label: "Gaming & Performance" },
        { id: "About",      icon: "", label: "About ValkyrieOS" }
    ]

    readonly property var filteredSections: searchQuery.trim() === ""
        ? sections
        : sections.filter(s => s.label.toLowerCase().includes(searchQuery.trim().toLowerCase()))

    onVisibleChanged: {
        if (visible) {
            printerProc.running = true
            powerGetProc.running = true
            wifiScanProc.running = true
        }
    }

    Process { id: volProc; command: ["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", Math.round(settingsWin.volume * 100) + "%"] }
    Process { id: wifiToggleProc; command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/net-bt-audio.sh", "wifi-toggle"] }
    Process { id: btToggleProc; command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/net-bt-audio.sh", "bt-toggle"] }
    Process { id: nightProc; command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/sys-tools.sh", "nightlight-toggle"] }

    Process {
        id: wallProc
        property string wallPath: settingsWin.activeWallpaper
        command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/set-wallpaper.sh", wallPath]
    }
    Process {
        id: printerProc
        command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/sys-tools.sh", "printers"]
        stdout: SplitParser { onRead: d => settingsWin.printerList = d.trim() || "None configured" }
    }
    Process {
        id: powerGetProc
        command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/sys-tools.sh", "power-get"]
        stdout: SplitParser { onRead: d => settingsWin.powerProfile = d.trim() || "balanced" }
    }
    Process {
        id: powerSetProc
        property string prof: "balanced"
        command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/sys-tools.sh", "power-set", prof]
    }
    Process {
        id: wifiScanProc
        command: ["bash", settingsWin.shellRoot.shellDir + "/scripts/sys-tools.sh", "wifi-list"]
        stdout: SplitParser {
            onRead: d => {
                const lines = d.trim().split("\n").filter(x => x.length > 0)
                settingsWin.wifiNetworks = lines.map(l => {
                    const p = l.split(":")
                    return { ssid: p[0] || "Hidden", sig: p[1] || "0", sec: p[2] || "" }
                })
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: 18
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.frostBorder

        opacity: settingsWin.visible ? 1.0 : 0.0
        scale:   settingsWin.visible ? 1.0 : 0.95
        Behavior on opacity { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutCubic } }
        Behavior on scale   { NumberAnimation { duration: Theme.animMed; easing.type: Easing.OutBack } }

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // macOS-style Left Sidebar
            Rectangle {
                Layout.fillHeight: true
                width: 235
                color: "#77161A22"
                radius: 18

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 10

                    Text {
                        text: "  Settings"
                        color: Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 15
                        font.bold: true
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        height: 32
                        radius: 8
                        color: Theme.fjord
                        border.width: 1
                        border.color: Theme.frostBorder
                        TextField {
                            anchors.fill: parent
                            anchors.leftMargin: 8; anchors.rightMargin: 8
                            placeholderText: "Search Settings..."
                            placeholderTextColor: Theme.slateText
                            color: Theme.glacier
                            font.family: Theme.fontSans
                            font.pixelSize: 12
                            background: Item {}
                            onTextChanged: settingsWin.searchQuery = text
                        }
                    }

                    ListView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 4
                        clip: true
                        model: settingsWin.filteredSections

                        delegate: Rectangle {
                            required property var modelData
                            width: ListView.view.width
                            height: 34
                            radius: 8
                            readonly property bool selected: settingsWin.activeSection === modelData.id
                            color: selected ? "#3388C0D0" : (sma.containsMouse ? Theme.fjord : "transparent")
                            border.width: selected ? 1 : 0
                            border.color: Theme.ice
                            Behavior on color { ColorAnimation { duration: Theme.animFast } }

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 10; anchors.rightMargin: 10
                                spacing: 10
                                Text { text: modelData.icon; color: selected ? Theme.ice : Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 13 }
                                Text { text: modelData.label; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 12; font.weight: selected ? Font.DemiBold : Font.Normal; elide: Text.ElideRight; Layout.fillWidth: true }
                            }
                            MouseArea {
                                id: sma; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                onClicked: settingsWin.activeSection = modelData.id
                            }
                        }
                    }
                }
            }

            Rectangle { Layout.fillHeight: true; width: 1; color: Theme.frostBorder }

            // Right Content Pane
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 12

                RowLayout {
                    Layout.fillWidth: true
                    Layout.topMargin: 16; Layout.leftMargin: 20; Layout.rightMargin: 20
                    Text { text: settingsWin.activeSection; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 18; font.bold: true }
                    Item { Layout.fillWidth: true }
                    Text {
                        text: "✕"; color: Theme.slateText; font.pixelSize: 14
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: settingsWin.shellRoot.settingsVisible = false }
                    }
                }

                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.leftMargin: 20; Layout.rightMargin: 20; Layout.bottomMargin: 20

                    // Appearance & 4-Wallpaper Picker
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Appearance"
                        spacing: 12

                        Rectangle {
                            Layout.fillWidth: true; height: 84; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: 12; spacing: 8
                                Text { text: "Nordic Accent Mood"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 12; font.bold: true }
                                RowLayout {
                                    spacing: 10
                                    Repeater {
                                        model: [
                                            { id: "ice", name: "Ice Aurora", col: "#88C0D0" },
                                            { id: "amber", name: "Amber Hearth", col: "#EBCB8B" },
                                            { id: "crimson", name: "Frost Crimson", col: "#BF616A" }
                                        ]
                                        delegate: Rectangle {
                                            required property var modelData
                                            height: 30; width: mTxt.implicitWidth + 30; radius: 8
                                            color: Theme.currentMood === modelData.id ? "#3388C0D0" : Theme.obsidianSolid
                                            border.width: 1; border.color: Theme.currentMood === modelData.id ? modelData.col : Theme.frostBorder
                                            RowLayout {
                                                anchors.centerIn: parent; spacing: 6
                                                Rectangle { width: 10; height: 10; radius: 5; color: modelData.col }
                                                Text { id: mTxt; text: modelData.name; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 11 }
                                            }
                                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Theme.setMood(modelData.id) }
                                        }
                                    }
                                }
                            }
                        }

                        Rectangle {
                            Layout.fillWidth: true; Layout.fillHeight: true; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: 12; spacing: 10
                                Text { text: "Nordic Wallpaper Collection"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 12; font.bold: true }
                                GridView {
                                    Layout.fillWidth: true; Layout.fillHeight: true; clip: true
                                    cellWidth: 256; cellHeight: 145
                                    model: settingsWin.wallpapers
                                    delegate: Rectangle {
                                        required property var modelData
                                        width: 244; height: 134; radius: 10; color: Theme.obsidianSolid
                                        border.width: settingsWin.activeWallpaper === modelData.path ? 2 : 1
                                        border.color: settingsWin.activeWallpaper === modelData.path ? Theme.ice : Theme.frostBorder
                                        ColumnLayout {
                                            anchors.fill: parent; anchors.margins: 6; spacing: 4
                                            Image {
                                                Layout.fillWidth: true; Layout.fillHeight: true
                                                source: modelData.path; fillMode: Image.PreserveAspectCrop
                                            }
                                            Text { text: modelData.name; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 11; Layout.alignment: Qt.AlignHCenter }
                                        }
                                        MouseArea {
                                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                            onClicked: {
                                                settingsWin.activeWallpaper = modelData.path
                                                wallProc.wallPath = modelData.path
                                                wallProc.running = true
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Display & Night Light
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Display"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 64; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                ColumnLayout {
                                    Text { text: "Night Light (wlsunset 4200K)"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                    Text { text: "Reduces blue light on Wayland displays"; color: Theme.slateText; font.family: Theme.fontSans; font.pixelSize: 11 }
                                }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 90; height: 30; radius: 8; color: Theme.amber
                                    Text { anchors.centerIn: parent; text: "Toggle"; color: Theme.obsidianSolid; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: nightProc.running = true }
                                }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }

                    // Wi-Fi & Network
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Network"
                        spacing: 10
                        Rectangle {
                            Layout.fillWidth: true; height: 58; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 12
                                ColumnLayout {
                                    Text { text: "Wi-Fi (" + settingsWin.shellRoot.wifiName + ")"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                    Text { text: "NetworkManager + Avahi mDNS active"; color: Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 10 }
                                }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 74; height: 28; radius: 8; color: Theme.ice
                                    Text { anchors.centerIn: parent; text: "Toggle"; color: Theme.obsidianSolid; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: wifiToggleProc.running = true }
                                }
                                Rectangle {
                                    width: 84; height: 28; radius: 8; color: Theme.obsidianSolid; border.width: 1; border.color: Theme.ice
                                    Text { anchors.centerIn: parent; text: "nmtui"; color: Theme.ice; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: settingsWin.shellRoot.launchApp("valkyrie-terminal -- nmtui") }
                                }
                            }
                        }
                        ListView {
                            Layout.fillWidth: true; Layout.fillHeight: true; clip: true; spacing: 4
                            model: settingsWin.wifiNetworks
                            delegate: Rectangle {
                                required property var modelData
                                width: ListView.view.width; height: 34; radius: 8; color: Theme.fjord
                                RowLayout {
                                    anchors.fill: parent; anchors.leftMargin: 12; anchors.rightMargin: 12
                                    Text { text: "  " + modelData.ssid; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 12; Layout.fillWidth: true }
                                    Text { text: modelData.sig + "%"; color: Theme.ice; font.family: Theme.fontMono; font.pixelSize: 10 }
                                }
                            }
                        }
                    }

                    // Bluetooth
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Bluetooth"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 64; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                ColumnLayout {
                                    Text { text: "Bluetooth"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                    Text { text: settingsWin.shellRoot.btOn ? "Powered On" : "Powered Off"; color: Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 11 }
                                }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 78; height: 30; radius: 8; color: Theme.ice
                                    Text { anchors.centerIn: parent; text: "Toggle"; color: Theme.obsidianSolid; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: btToggleProc.running = true }
                                }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }

                    // Sound
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Sound"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 86; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: 14; spacing: 8
                                Text { text: "Output Device: " + settingsWin.shellRoot.audioSink; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 12; font.bold: true }
                                Slider {
                                    Layout.fillWidth: true; from: 0; to: 1; value: settingsWin.volume
                                    onMoved: { settingsWin.volume = value; volProc.running = true }
                                }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }

                    // Printers & Scanners (CUPS + Avahi)
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Printers"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 76; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                ColumnLayout {
                                    Text { text: "CUPS Printers & Network Scanners"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                    Text { text: "Detected: " + settingsWin.printerList; color: Theme.ice; font.family: Theme.fontMono; font.pixelSize: 11 }
                                }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 114; height: 30; radius: 8; color: Theme.ice
                                    Text { anchors.centerIn: parent; text: "Add / Manage"; color: Theme.obsidianSolid; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: settingsWin.shellRoot.launchApp("system-config-printer") }
                                }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }

                    // Power & Battery
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Power"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 64; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                ColumnLayout {
                                    Text {
                                        text: settingsWin.shellRoot.batPercent >= 0
                                            ? ("Battery: " + settingsWin.shellRoot.batPercent + "% (" + settingsWin.shellRoot.batStatus + ")")
                                            : "Power Source: AC / Desktop"
                                        color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true
                                    }
                                    Text {
                                        text: "Screen Time Today: " + settingsWin.shellRoot.screenTime
                                        color: Theme.ice; font.family: Theme.fontMono; font.pixelSize: 11
                                    }
                                }
                                Item { Layout.fillWidth: true }
                            }
                        }
                        Rectangle {
                            Layout.fillWidth: true; height: 84; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: 14; spacing: 8
                                Text { text: "Power Profile (" + settingsWin.powerProfile + ")"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                RowLayout {
                                    spacing: 8
                                    Repeater {
                                        model: ["power-saver", "balanced", "performance"]
                                        delegate: Rectangle {
                                            required property string modelData
                                            height: 30; width: 110; radius: 8
                                            color: settingsWin.powerProfile === modelData ? Theme.ice : Theme.obsidianSolid
                                            border.width: 1; border.color: Theme.frostBorder
                                            Text { anchors.centerIn: parent; text: modelData; color: settingsWin.powerProfile === modelData ? Theme.obsidianSolid : Theme.glacier; font.family: Theme.fontMono; font.pixelSize: 10; font.bold: true }
                                            MouseArea {
                                                anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                                onClicked: {
                                                    settingsWin.powerProfile = modelData
                                                    powerSetProc.prof = modelData
                                                    powerSetProc.running = true
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }

                    // Touch ID & Security
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Security"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 64; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                ColumnLayout {
                                    Text { text: "Fingerprint Unlock (fprintd)"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                    Text { text: "SDDM login, Lock Screen, and terminal sudo"; color: Theme.slateText; font.family: Theme.fontSans; font.pixelSize: 11 }
                                }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 104; height: 30; radius: 8; color: Theme.ice
                                    Text { anchors.centerIn: parent; text: "Enroll Finger"; color: Theme.obsidianSolid; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: settingsWin.shellRoot.launchApp("valkyrie-terminal -- bash -c 'valkyrie-fingerprint; read -p \"Press Enter...\"'") }
                                }
                            }
                        }
                        Rectangle {
                            Layout.fillWidth: true; height: 64; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                ColumnLayout {
                                    Text { text: "UEFI Secure Boot (sbctl)"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                    Text { text: "Enroll keys & auto-sign kernel updates"; color: Theme.slateText; font.family: Theme.fontSans; font.pixelSize: 11 }
                                }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 104; height: 30; radius: 8; color: Theme.aurora
                                    Text { anchors.centerIn: parent; text: "Configure"; color: Theme.obsidianSolid; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: settingsWin.shellRoot.launchApp("valkyrie-terminal -- bash -c 'valkyrie-secureboot; read -p \"Press Enter...\"'") }
                                }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }

                    // Gaming & Performance
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "Gaming"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 60; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                Text { text: "Valkyrie Game Mode"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 90; height: 30; radius: 8
                                    color: settingsWin.shellRoot.gameMode ? Theme.amber : Theme.obsidianSolid
                                    border.width: 1; border.color: Theme.amber
                                    Text { anchors.centerIn: parent; text: settingsWin.shellRoot.gameMode ? "Active" : "Enable"; color: settingsWin.shellRoot.gameMode ? Theme.obsidianSolid : Theme.amber; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: settingsWin.shellRoot.toggleGameMode() }
                                }
                            }
                        }
                        Rectangle {
                            Layout.fillWidth: true; height: 60; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 14
                                Text { text: "LACT GPU Tuner"; color: Theme.glacier; font.family: Theme.fontSans; font.pixelSize: 13; font.bold: true }
                                Item { Layout.fillWidth: true }
                                Rectangle {
                                    width: 90; height: 30; radius: 8; color: Theme.ice
                                    Text { anchors.centerIn: parent; text: "Open LACT"; color: Theme.obsidianSolid; font.bold: true; font.pixelSize: 11 }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: settingsWin.shellRoot.launchApp("lact") }
                                }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }

                    // About ValkyrieOS
                    ColumnLayout {
                        anchors.fill: parent
                        visible: settingsWin.activeSection === "About"
                        spacing: 12
                        Rectangle {
                            Layout.fillWidth: true; height: 170; radius: 12; color: Theme.fjord; border.width: 1; border.color: Theme.frostBorder
                            ColumnLayout {
                                anchors.fill: parent; anchors.margins: 18; spacing: 8
                                Text { text: "ᚹ  ValkyrieOS Linux"; color: Theme.ice; font.family: Theme.fontSans; font.pixelSize: 18; font.bold: true }
                                Text { text: "Compositor: Odin Pure-Wayland (Rust / Smithay)"; color: Theme.glacier; font.family: Theme.fontMono; font.pixelSize: 11 }
                                Text { text: "Shell: Valkyrie Shell (Quickshell Qt6)"; color: Theme.glacier; font.family: Theme.fontMono; font.pixelSize: 11 }
                                Text { text: "Kernel: linux-cachyos (scx_lavd + ZRAM)"; color: Theme.glacier; font.family: Theme.fontMono; font.pixelSize: 11 }
                                Text { text: "Bootloader: systemd-boot (UEFI)"; color: Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 11 }
                            }
                        }
                        Item { Layout.fillHeight: true }
                    }
                }
            }
        }
    }
}
