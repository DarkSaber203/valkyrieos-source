import QtQuick
import QtQuick.Effects
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import QtQml.Models
import Valkyrie

// Quick Settings, above the taskbar's status icons: hosted by a resident process so opening is
// instant. Wi-Fi, Bluetooth (both with expandable device/network lists), night light,
// Do not disturb and the power mode, then volume and brightness.
QtObject {
    id: root

    property Shell theme: Shell { id: look }
    property var panelObject: null
    property QuickModel service: QuickModel {
        id: quick
        onOpenChanged: {
            if (open) {
                look.reload()
                panelMaker.active = true
                quick.refresh()
            } else if (root.panelObject) {
                root.panelObject.close()
            }
        }
    }

    // Keep readings fresh only while the panel is visible (live throughput in Networks, live streams in Audio).
    property Timer refreshTimer: Timer {
        interval: quick.mode === "networks" || quick.mode === "audio" ? 2000 : quick.mode === "battery" || quick.mode === "bluetooth" ? 5000 : 3000
        repeat: true
        running: panelMaker.active
        onTriggered: {
            look.reload()
            quick.refresh()
            if (quick.mode === "networks")
                quick.loadNetworks(false)
            else if (quick.mode === "bluetooth")
                quick.loadBluetooth(false)
            else if (quick.mode === "audio")
                quick.loadAudio()
            else if (quick.mode === "battery")
                quick.loadBattery()
        }
    }

    function panelGone() {
        panelMaker.active = false
        if (quick.open)
            Qt.callLater(() => panelMaker.active = true)
    }

    property Instantiator panelWindow: Instantiator {
        id: panelMaker
        active: false
        Component.onCompleted: if (quick.open) active = true
        onObjectAdded: (index, object) => root.panelObject = object
        onObjectRemoved: (index, object) => {
            if (root.panelObject === object)
                root.panelObject = null
        }
        delegate: PanelWindow {
            id: win
            shell: look
            scope: "valkyrie-quick-settings"
            spot: quick.spot
            fromEnd: true
            // Even the overview needs keyboard focus so PanelWindow's Escape shortcut closes
            // this popup instead of sending Escape to the window underneath it. The drawers
            // also use keyboard input for their search/password fields.
            keyboard: true
            quits: false
            panelWidth: quick.mode === "quick" || quick.mode === "battery" ? 356 : 410
            panelHeight: (quick.mode === "networks" ? networksView.implicitHeight
                         : quick.mode === "bluetooth" ? bluetoothView.implicitHeight
                         : quick.mode === "audio" ? audioView.implicitHeight
                         : quick.mode === "battery" ? batteryView.implicitHeight
                         : column.implicitHeight) + 32

            onDismissing: quick.closePanel()
            onFinished: root.panelGone()

            readonly property var tiles: JSON.parse(quick.tiles || "{}")
            readonly property var tileConfig: JSON.parse(quick.tileConfig || "{}")
            readonly property var media: JSON.parse(quick.mprisJson || "{}")
            readonly property var wifiItems: JSON.parse(quick.wifiList || "[]")
            readonly property var btItems: JSON.parse(quick.btList || "[]")
            readonly property var soundItems: JSON.parse(quick.soundList || "[]")
            property string drawer: ""
            property string wifiAskSsid: ""
            property string wifiAskSec: ""

            function openDrawer(kind) {
                win.wifiAskSsid = ""
                win.wifiAskSec = ""
                quick.clearDrawerStatus()
                if (win.drawer === kind) {
                    win.drawer = ""
                    return
                }
                win.drawer = kind
                if (kind === "wifi")
                    quick.loadWifi(false)
                else if (kind === "bluetooth")
                    quick.loadBluetooth(false)
                else if (kind === "sound")
                    quick.loadOutputs()
            }

            ValkyrieMenu { id: quietMenu; shell: look }

            function quickTileModels() {
                const labels = ({ wifi: "Wi-Fi", bluetooth: "Bluetooth", night: "Night light", quiet: "Do not disturb", power: "Power mode" })
                const order = Array.isArray(win.tileConfig.order) ? win.tileConfig.order : Object.keys(labels)
                return order.filter(id => labels[id] !== undefined).map(id => [id, labels[id]])
            }

            NetworksPopup {
                id: networksView
                visible: quick.mode === "networks"
                anchors.fill: parent
                anchors.margins: 16
                shell: look
                service: quick
                panelWin: win
                wifiOn: !!(win.tiles.wifi && win.tiles.wifi.on)
            }

            BluetoothPopup {
                id: bluetoothView
                visible: quick.mode === "bluetooth"
                anchors.fill: parent
                anchors.margins: 16
                shell: look
                service: quick
                panelWin: win
                btAvailable: !!(win.tiles.bluetooth && win.tiles.bluetooth.on !== null && win.tiles.bluetooth.on !== undefined)
                btOn: !!(win.tiles.bluetooth && win.tiles.bluetooth.on === true)
            }

            AudioPopup {
                id: audioView
                visible: quick.mode === "audio"
                anchors.fill: parent
                anchors.margins: 16
                shell: look
                service: quick
                panelWin: win
            }

            BatteryPopup {
                id: batteryView
                visible: quick.mode === "battery"
                anchors.fill: parent
                anchors.margins: 16
                shell: look
                service: quick
                panelWin: win
            }

            ColumnLayout {
                id: column
                visible: quick.mode === "quick"
                anchors.fill: parent
                anchors.margins: 16
                spacing: 10

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    Text {
                        text: look.tr("Quick settings")
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(15 * look.textScale)
                        font.weight: Font.DemiBold
                        Layout.fillWidth: true
                    }
                    Text {
                        visible: quick.battery !== ""
                        text: quick.battery
                        color: look.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * look.textScale)
                    }
                    Repeater {
                        model: [
                            ["system-lock-screen-symbolic", "Lock screen", () => { win.close(); quick.lock() }],
                            ["emblem-system-symbolic", "All settings", () => { look.run("valkyrie-settings", ""); win.close() }],
                        ]
                        delegate: Rectangle {
                            required property var modelData
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 28
                            radius: 14
                            color: headArea.containsMouse ? look.alpha(look.raised, 0.9) : "transparent"
                            scale: headArea.containsMouse ? 1.14 : 1
                            Behavior on scale { NumberAnimation { duration: 100 } }
                            IconImage {
                                anchors.centerIn: parent
                                name: modelData[0]
                                width: 16; height: 16
                                sourceSize: Qt.size(16, 16)
                                color: look.text
                            }
                            MouseArea {
                                id: headArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: modelData[2]()
                            }
                            Accessible.role: Accessible.Button
                            Accessible.name: look.tr(modelData[1])
                        }
                    }
                }

                GridLayout {
                    Layout.fillWidth: true
                    columns: 2
                    rowSpacing: 8
                    columnSpacing: 8
                    uniformCellWidths: true
                    Repeater {
                        model: win.quickTileModels()
                        delegate: QuickTile {
                            id: quickTile
                            required property var modelData
                            readonly property bool timerTile: modelData[0] === "quiet"
                            shell: look
                            Layout.fillWidth: true
                            name: modelData[1]
                            reading: timerTile
                                     ? { on: look.doNotDisturb, icon: "valkyrie-bell-off-symbolic",
                                         text: look.quietMinutes > 0 ? look.quietMinutes + " " + look.tr("min left")
                                                                    : look.tr(look.doNotDisturb ? "On" : "Off") }
                                     : (win.tiles[modelData[0]] || ({}))
                            expandable: timerTile || modelData[0] === "wifi" || modelData[0] === "bluetooth"
                            expanded: win.drawer === modelData[0]
                            onClicked: {
                                if (timerTile) look.toggle("do_not_disturb")
                                else quick.toggle(modelData[0])
                            }
                            onExpandClicked: {
                                if (timerTile) quietMenu.show(quietMenu.quietTimers(), quickTile, width - 20, height)
                                else win.openDrawer(modelData[0])
                            }
                        }
                    }
                }

                // A small MPRIS2 card for music players, browsers and video apps.
                Rectangle {
                    visible: !!win.media.available
                    Layout.fillWidth: true
                    Layout.preferredHeight: mediaColumn.implicitHeight + 18
                    radius: 14
                    color: look.alpha(look.panel, 0.92)
                    border.width: 1
                    border.color: look.alpha(look.accent, 0.35)

                    RowLayout {
                        id: mediaColumn
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8
                        Rectangle {
                            id: coverBox
                            Layout.preferredWidth: 44
                            Layout.preferredHeight: 44
                            radius: 9
                            color: coverPicture.status === Image.Ready ? "transparent" : look.alpha(look.accent, 0.16)
                            // The cover, with round corners; the icon when there is none or it can't be loaded.
                            Image {
                                id: coverPicture
                                anchors.fill: parent
                                source: win.media.art || ""
                                sourceSize: Qt.size(176, 176)
                                fillMode: Image.PreserveAspectCrop
                                asynchronous: true
                                smooth: true
                                mipmap: true
                                visible: false
                            }
                            Item {
                                id: coverMask
                                anchors.fill: parent
                                layer.enabled: true
                                visible: false
                                Rectangle {
                                    anchors.fill: parent
                                    radius: coverBox.radius
                                }
                            }
                            MultiEffect {
                                anchors.fill: parent
                                source: coverPicture
                                visible: coverPicture.status === Image.Ready
                                maskEnabled: true
                                maskSource: coverMask
                            }
                            IconImage {
                                anchors.centerIn: parent
                                visible: coverPicture.status !== Image.Ready
                                name: win.media.playing ? "audio-x-generic-symbolic" : "media-playback-pause-symbolic"
                                width: 20
                                height: 20
                                sourceSize: Qt.size(20, 20)
                                color: look.accent
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            Text {
                                Layout.fillWidth: true
                                text: win.media.title || look.tr("Unknown track")
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }
                            Text {
                                Layout.fillWidth: true
                                text: win.media.artist || look.tr("Now playing")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(10.5 * look.textScale)
                                elide: Text.ElideRight
                            }
                        }
                        AbstractButton {
                            id: previousButton
                            enabled: !!win.media.canPrevious
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 32
                            contentItem: IconImage {
                                name: "media-skip-backward-symbolic"
                                sourceSize: Qt.size(16, 16)
                                color: previousButton.enabled ? look.text : look.dim
                            }
                            background: Rectangle {
                                radius: 14
                                color: previousButton.enabled && previousButton.hovered ? look.alpha(look.raised, 0.85) : "transparent"
                            }
                            onClicked: quick.mprisAction(win.media.player || "", "Previous")
                            Accessible.role: Accessible.Button
                            Accessible.name: look.tr("Previous track")
                        }
                        AbstractButton {
                            id: playPauseButton
                            enabled: !!win.media.canPlayPause
                            Layout.preferredWidth: 32
                            Layout.preferredHeight: 32
                            contentItem: IconImage {
                                name: win.media.playing ? "media-playback-pause-symbolic" : "media-playback-start-symbolic"
                                sourceSize: Qt.size(18, 18)
                                color: playPauseButton.enabled ? look.accent : look.dim
                            }
                            background: Rectangle {
                                radius: 16
                                color: playPauseButton.enabled && playPauseButton.hovered ? look.alpha(look.accent, 0.2) : "transparent"
                            }
                            onClicked: quick.mprisAction(win.media.player || "", "PlayPause")
                            Accessible.role: Accessible.Button
                            Accessible.name: win.media.playing ? look.tr("Pause") : look.tr("Play")
                        }
                        AbstractButton {
                            id: nextButton
                            enabled: !!win.media.canNext
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 32
                            contentItem: IconImage {
                                name: "media-skip-forward-symbolic"
                                sourceSize: Qt.size(16, 16)
                                color: nextButton.enabled ? look.text : look.dim
                            }
                            background: Rectangle {
                                radius: 14
                                color: nextButton.enabled && nextButton.hovered ? look.alpha(look.raised, 0.85) : "transparent"
                            }
                            onClicked: quick.mprisAction(win.media.player || "", "Next")
                            Accessible.role: Accessible.Button
                            Accessible.name: look.tr("Next track")
                        }
                    }
                }

                // Expandable Wi-Fi / Bluetooth connection drawer.
                Rectangle {
                    visible: win.drawer === "wifi" || win.drawer === "bluetooth"
                    Layout.fillWidth: true
                    Layout.preferredHeight: drawerCol.implicitHeight + 20
                    radius: 14
                    color: look.alpha(look.panel, 0.92)
                    border.width: 1
                    border.color: look.alpha(look.accent, 0.35)

                    ColumnLayout {
                        id: drawerCol
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            Text {
                                text: win.drawer === "wifi" ? look.tr("Wi-Fi networks") : look.tr("Bluetooth devices")
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                font.weight: Font.DemiBold
                                Layout.fillWidth: true
                            }
                            Rectangle {
                                Layout.preferredWidth: 26
                                Layout.preferredHeight: 26
                                radius: 13
                                color: scanArea.containsMouse ? look.alpha(look.raised, 0.9) : "transparent"
                                IconImage {
                                    anchors.centerIn: parent
                                    name: "view-refresh-symbolic"
                                    width: 14; height: 14
                                    sourceSize: Qt.size(14, 14)
                                    color: quick.drawerBusy ? look.accent : look.text
                                }
                                MouseArea {
                                    id: scanArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    enabled: !quick.drawerBusy
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (win.drawer === "wifi") quick.loadWifi(true)
                                        else quick.loadBluetooth(true)
                                    }
                                }
                            }
                            Rectangle {
                                Layout.preferredWidth: 26
                                Layout.preferredHeight: 26
                                radius: 13
                                color: cfgArea.containsMouse ? look.alpha(look.raised, 0.9) : "transparent"
                                IconImage {
                                    anchors.centerIn: parent
                                    name: "emblem-system-symbolic"
                                    width: 14; height: 14
                                    sourceSize: Qt.size(14, 14)
                                    color: look.dim
                                }
                                MouseArea {
                                    id: cfgArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        look.run("valkyrie-settings", win.drawer === "wifi" ? "network" : "bluetooth")
                                        win.close()
                                    }
                                }
                            }
                        }

                        Text {
                            visible: quick.drawerStatus !== ""
                            text: quick.drawerStatus
                            color: look.accent
                            font.family: "Inter"
                            font.pixelSize: Math.round(11.5 * look.textScale)
                            wrapMode: Text.WordWrap
                            Layout.fillWidth: true
                        }

                        // Inline password prompt when joining a new secured Wi-Fi network.
                        ColumnLayout {
                            visible: win.drawer === "wifi" && win.wifiAskSsid !== ""
                            Layout.fillWidth: true
                            spacing: 6
                            Text {
                                text: look.tr("Password for ") + win.wifiAskSsid
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6
                                TextField {
                                    id: wifiPass
                                    Layout.fillWidth: true
                                    implicitHeight: 32
                                    echoMode: TextInput.Password
                                    placeholderText: look.tr("Wi-Fi password")
                                    placeholderTextColor: look.dim
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    leftPadding: 10
                                    background: Rectangle {
                                        radius: 8
                                        color: look.alpha(look.raised, 0.9)
                                        border.width: wifiPass.activeFocus ? 1.5 : 1
                                        border.color: wifiPass.activeFocus ? look.accent : look.border
                                    }
                                    onAccepted: {
                                        quick.wifiConnect(win.wifiAskSsid, "", win.wifiAskSec, wifiPass.text)
                                        wifiPass.text = ""
                                        win.wifiAskSsid = ""
                                    }
                                }
                                StoreButton {
                                    shell: look
                                    text: look.tr("Join")
                                    primary: true
                                    onClicked: {
                                        quick.wifiConnect(win.wifiAskSsid, "", win.wifiAskSec, wifiPass.text)
                                        wifiPass.text = ""
                                        win.wifiAskSsid = ""
                                    }
                                }
                            }
                        }

                        // Wi-Fi list
                        ListView {
                            visible: win.drawer === "wifi"
                            Layout.fillWidth: true
                            Layout.preferredHeight: Math.min(200, Math.max(36, contentHeight))
                            clip: true
                            spacing: 4
                            model: win.wifiItems
                            delegate: Rectangle {
                                required property var modelData
                                width: ListView.view.width
                                height: 40
                                radius: 10
                                color: modelData.connected ? look.alpha(look.accent, 0.22)
                                    : wifiRowArea.containsMouse ? look.alpha(look.raised, 0.85) : "transparent"
                                border.width: modelData.connected ? 1 : 0
                                border.color: look.alpha(look.accent, 0.5)

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    spacing: 8
                                    Rectangle {
                                        Layout.preferredWidth: 7
                                        Layout.preferredHeight: 7
                                        radius: 4
                                        color: modelData.connected ? look.accent : look.alpha(look.dim, 0.4)
                                    }
                                    ColumnLayout {
                                        spacing: 0
                                        Layout.fillWidth: true
                                        Text {
                                            text: modelData.ssid
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(12.5 * look.textScale)
                                            font.weight: modelData.connected ? Font.DemiBold : Font.Normal
                                            elide: Text.ElideRight
                                            Layout.fillWidth: true
                                        }
                                        Text {
                                            text: modelData.connected ? look.tr("Connected")
                                                : (modelData.known ? look.tr("Saved") : modelData.securityLabel)
                                                  + (modelData.signal > 0 ? " · " + modelData.signal + "%" : "")
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(11 * look.textScale)
                                            elide: Text.ElideRight
                                            Layout.fillWidth: true
                                        }
                                    }
                                    Text {
                                        text: modelData.connected ? look.tr("Disconnect") : look.tr("Connect")
                                        color: modelData.connected ? look.dim : look.accent
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(11.5 * look.textScale)
                                        font.weight: Font.Medium
                                    }
                                }
                                MouseArea {
                                    id: wifiRowArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    enabled: !quick.drawerBusy
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (modelData.connected) {
                                            quick.wifiDisconnect(modelData.uuid || "", modelData.ssid)
                                        } else if (modelData.known || modelData.security === "open") {
                                            quick.wifiConnect(modelData.ssid, modelData.uuid || "", modelData.security, "")
                                        } else if (modelData.security === "other") {
                                            look.run("valkyrie-settings", "network")
                                            win.close()
                                        } else {
                                            win.wifiAskSsid = modelData.ssid
                                            win.wifiAskSec = modelData.security
                                            wifiPass.text = ""
                                            wifiPass.forceActiveFocus()
                                        }
                                    }
                                }
                            }
                            Text {
                                visible: win.drawer === "wifi" && win.wifiItems.length === 0
                                anchors.centerIn: parent
                                text: quick.drawerBusy ? look.tr("Scanning…") : look.tr("No Wi-Fi networks found")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }
                        }

                        // Bluetooth list
                        ListView {
                            visible: win.drawer === "bluetooth"
                            Layout.fillWidth: true
                            Layout.preferredHeight: Math.min(200, Math.max(36, contentHeight))
                            clip: true
                            spacing: 4
                            model: win.btItems
                            delegate: Rectangle {
                                required property var modelData
                                width: ListView.view.width
                                height: 40
                                radius: 10
                                color: modelData.connected ? look.alpha(look.accent, 0.22)
                                    : btRowArea.containsMouse ? look.alpha(look.raised, 0.85) : "transparent"
                                border.width: modelData.connected ? 1 : 0
                                border.color: look.alpha(look.accent, 0.5)

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    spacing: 8
                                    Rectangle {
                                        Layout.preferredWidth: 7
                                        Layout.preferredHeight: 7
                                        radius: 4
                                        color: modelData.connected ? look.accent : look.alpha(look.dim, 0.4)
                                    }
                                    ColumnLayout {
                                        spacing: 0
                                        Layout.fillWidth: true
                                        Text {
                                            text: modelData.name
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(12.5 * look.textScale)
                                            font.weight: modelData.connected ? Font.DemiBold : Font.Normal
                                            elide: Text.ElideRight
                                            Layout.fillWidth: true
                                        }
                                        Text {
                                            text: modelData.connected ? look.tr("Connected")
                                                : modelData.paired ? look.tr("Paired") : look.tr("Available")
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(11 * look.textScale)
                                            elide: Text.ElideRight
                                            Layout.fillWidth: true
                                        }
                                    }
                                    Text {
                                        text: modelData.connected ? look.tr("Disconnect")
                                            : modelData.paired ? look.tr("Connect") : look.tr("Pair")
                                        color: modelData.connected ? look.dim : look.accent
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(11.5 * look.textScale)
                                        font.weight: Font.Medium
                                    }
                                }
                                MouseArea {
                                    id: btRowArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    enabled: !quick.drawerBusy
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: quick.btToggle(modelData.address, !modelData.connected, modelData.paired)
                                }
                            }
                            Text {
                                visible: win.drawer === "bluetooth" && win.btItems.length === 0
                                anchors.centerIn: parent
                                text: quick.drawerBusy ? look.tr("Scanning…") : look.tr("No Bluetooth devices found")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 4
                    LevelSlider {
                        Layout.fillWidth: true
                        shell: look
                        name: "Volume"
                        iconName: quick.muted ? "audio-volume-muted-symbolic"
                            : quick.volume <= 33 ? "audio-volume-low-symbolic"
                            : quick.volume <= 66 ? "audio-volume-medium-symbolic" : "audio-volume-high-symbolic"
                        level: quick.volume
                        onMoved: (level) => quick.changeVolume(level)
                        onIconClicked: quick.toggleMute()
                    }
                    // Opens the list of sound outputs under the slider.
                    Rectangle {
                        Layout.preferredWidth: 30
                        Layout.preferredHeight: 30
                        radius: 15
                        color: win.drawer === "sound" ? look.alpha(look.accent, 0.22)
                            : outArea.containsMouse ? look.alpha(look.raised, 0.9) : "transparent"
                        IconImage {
                            anchors.centerIn: parent
                            // The same chevron as the Wi-Fi and Bluetooth tiles.
                            name: "go-next-symbolic"
                            width: 14; height: 14
                            sourceSize: Qt.size(14, 14)
                            color: win.drawer === "sound" ? look.accent : look.text
                            rotation: win.drawer === "sound" ? 90 : 0
                            Behavior on rotation { NumberAnimation { duration: 130 } }
                        }
                        MouseArea {
                            id: outArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: win.openDrawer("sound")
                        }
                        Accessible.role: Accessible.Button
                        Accessible.name: look.tr("Sound output")
                    }
                }

                // Sound outputs: click one to send sound there.
                Rectangle {
                    visible: win.drawer === "sound"
                    Layout.fillWidth: true
                    Layout.preferredHeight: outCol.implicitHeight + 20
                    radius: 14
                    color: look.alpha(look.panel, 0.92)
                    border.width: 1
                    border.color: look.alpha(look.accent, 0.35)

                    ColumnLayout {
                        id: outCol
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 10
                        spacing: 4

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                Layout.fillWidth: true
                                text: look.tr("Sound output")
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                font.weight: Font.DemiBold
                            }
                            Rectangle {
                                Layout.preferredWidth: 26
                                Layout.preferredHeight: 26
                                radius: 13
                                color: soundCfg.containsMouse ? look.alpha(look.raised, 0.9) : "transparent"
                                IconImage {
                                    anchors.centerIn: parent
                                    name: "emblem-system-symbolic"
                                    width: 14; height: 14
                                    sourceSize: Qt.size(14, 14)
                                    color: look.dim
                                }
                                MouseArea {
                                    id: soundCfg
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        look.run("valkyrie-settings", "sound")
                                        win.close()
                                    }
                                }
                            }
                        }
                        Text {
                            visible: quick.drawerStatus !== ""
                            text: quick.drawerStatus
                            color: look.accent
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }
                        Repeater {
                            model: win.soundItems
                            delegate: Rectangle {
                                id: outRow
                                required property var modelData
                                Layout.fillWidth: true
                                Layout.preferredHeight: 36
                                radius: 10
                                color: modelData.current ? look.alpha(look.accent, 0.22)
                                    : outRowArea.containsMouse ? look.alpha(look.raised, 0.85) : "transparent"
                                border.width: modelData.current ? 1 : 0
                                border.color: look.alpha(look.accent, 0.5)
                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    spacing: 8
                                    IconImage {
                                        name: /bluez/.test(outRow.modelData.name) ? "audio-headphones-symbolic"
                                            : /hdmi/i.test(outRow.modelData.name) ? "video-display-symbolic"
                                            : "audio-speakers-symbolic"
                                        Layout.preferredWidth: 16
                                        Layout.preferredHeight: 16
                                        sourceSize: Qt.size(16, 16)
                                        color: outRow.modelData.current ? look.accent : look.text
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: outRow.modelData.text
                                        color: look.text
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12.5 * look.textScale)
                                        font.weight: outRow.modelData.current ? Font.DemiBold : Font.Normal
                                        elide: Text.ElideRight
                                    }
                                }
                                MouseArea {
                                    id: outRowArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    enabled: !quick.drawerBusy && !outRow.modelData.current
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: quick.setOutput(outRow.modelData.name)
                                }
                                Accessible.role: Accessible.RadioButton
                                Accessible.name: modelData.text
                                Accessible.checked: modelData.current
                            }
                        }
                        Text {
                            visible: win.soundItems.length === 0
                            text: look.tr("No sound outputs found")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }
                    }
                }
                LevelSlider {
                    visible: quick.brightness >= 0
                    Layout.fillWidth: true
                    shell: look
                    name: "Brightness"
                    iconName: "display-brightness-symbolic"
                    from: 1
                    level: Math.max(1, quick.brightness)
                    onMoved: (level) => quick.changeBrightness(level)
                }
            }
        }
    }
}
