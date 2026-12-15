import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Plasma-inspired Networks tray popup: header (< Back, Networks, Settings, Pin),
// Wi-Fi / Airplane / Hotspot / Search toolbar, Connected (live ↓/↑ throughput, Disconnect, details),
// Known networks (Auto-connect toggle, Connect, Forget), and nearby Available Wi-Fi networks.
ColumnLayout {
    id: netRoot
    required property var shell
    required property var service
    required property var panelWin
    property bool wifiOn: false
    property string askSsid: ""
    property string askSec: ""
    property string expandedKey: ""

    readonly property var connectedList: JSON.parse(service.netConnected || "[]")
    readonly property var wifiAll: JSON.parse(service.wifiList || "[]")
    readonly property string query: searchBox.text.trim().toLowerCase()
    readonly property var knownList: wifiAll.filter(w =>
        !w.connected && w.known && (query === "" || (w.ssid || "").toLowerCase().includes(query))
    )
    readonly property var availableList: wifiAll.filter(w =>
        !w.connected && !w.known && (query === "" || (w.ssid || "").toLowerCase().includes(query))
    )
    readonly property var filteredConnected: connectedList.filter(c =>
        query === "" || (c.name || "").toLowerCase().includes(query)
    )

    spacing: 10

    // Header
    RowLayout {
        Layout.fillWidth: true
        spacing: 6

        Rectangle {
            Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 14
            color: backArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent"
            IconImage { anchors.centerIn: parent; name: "go-previous-symbolic"; width: 15; height: 15; sourceSize: Qt.size(15, 15); color: shell.text }
            MouseArea { id: backArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: service.switchMode("quick") }
            ToolTip.visible: backArea.containsMouse; ToolTip.text: shell.tr("Quick settings"); ToolTip.delay: 450
        }

        Text {
            text: shell.tr("Networks")
            color: shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(15 * shell.textScale)
            font.weight: Font.DemiBold
            Layout.fillWidth: true
        }

        Rectangle {
            Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 14
            color: scanArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent"
            IconImage { anchors.centerIn: parent; name: "view-refresh-symbolic"; width: 15; height: 15; sourceSize: Qt.size(15, 15); color: shell.text }
            MouseArea { id: scanArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: service.loadNetworks(true) }
            ToolTip.visible: scanArea.containsMouse; ToolTip.text: shell.tr("Scan"); ToolTip.delay: 450
        }

        Rectangle {
            Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 14
            color: cfgArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent"
            IconImage { anchors.centerIn: parent; name: "emblem-system-symbolic"; width: 15; height: 15; sourceSize: Qt.size(15, 15); color: shell.text }
            MouseArea {
                id: cfgArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                onClicked: { shell.run("valkyrie-settings", "network"); if (!panelWin.pinned) panelWin.close() }
            }
            ToolTip.visible: cfgArea.containsMouse; ToolTip.text: shell.tr("Network settings"); ToolTip.delay: 450
        }

        Rectangle {
            Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 14
            color: panelWin.pinned ? shell.alpha(shell.accent, 0.28) : (pinArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent")
            border.width: panelWin.pinned ? 1 : 0
            border.color: shell.alpha(shell.accent, 0.7)
            IconImage { anchors.centerIn: parent; name: "view-pin-symbolic"; width: 15; height: 15; sourceSize: Qt.size(15, 15); color: panelWin.pinned ? shell.accent : shell.text }
            MouseArea { id: pinArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: panelWin.pinned = !panelWin.pinned }
            ToolTip.visible: pinArea.containsMouse; ToolTip.text: panelWin.pinned ? shell.tr("Unpin popup") : shell.tr("Keep popup open"); ToolTip.delay: 450
        }
    }

    // Quick toggle toolbar: Wi-Fi, Airplane, Hotspot, Search
    RowLayout {
        Layout.fillWidth: true
        spacing: 6

        // Wi-Fi toggle pill
        Rectangle {
            Layout.preferredHeight: 30; Layout.preferredWidth: 50; radius: 15
            color: netRoot.wifiOn ? shell.alpha(shell.accent, 0.28) : shell.alpha(shell.raised, 0.8)
            border.width: 1
            border.color: netRoot.wifiOn ? shell.alpha(shell.accent, 0.75) : shell.alpha(shell.border, 0.8)
            IconImage {
                anchors.centerIn: parent
                name: netRoot.wifiOn ? "network-wireless-symbolic" : "network-wireless-disabled-symbolic"
                width: 16; height: 16; sourceSize: Qt.size(16, 16)
                color: netRoot.wifiOn ? shell.accent : shell.dim
            }
            MouseArea {
                id: wifiSw; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                onClicked: service.toggle("wifi")
            }
            ToolTip.visible: wifiSw.containsMouse; ToolTip.text: shell.tr(netRoot.wifiOn ? "Turn Wi-Fi off" : "Turn Wi-Fi on"); ToolTip.delay: 400
        }

        // Airplane mode toggle pill
        Rectangle {
            Layout.preferredHeight: 30; Layout.preferredWidth: 44; radius: 15
            color: service.airplane ? shell.alpha(shell.accent, 0.28) : shell.alpha(shell.raised, 0.8)
            border.width: 1
            border.color: service.airplane ? shell.alpha(shell.accent, 0.75) : shell.alpha(shell.border, 0.8)
            IconImage {
                anchors.centerIn: parent
                name: "airplane-mode-symbolic"
                width: 16; height: 16; sourceSize: Qt.size(16, 16)
                color: service.airplane ? shell.accent : shell.dim
            }
            MouseArea { id: airSw; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: service.toggleAirplane() }
            ToolTip.visible: airSw.containsMouse; ToolTip.text: shell.tr("Airplane mode"); ToolTip.delay: 400
        }

        // Hotspot button
        Rectangle {
            Layout.preferredHeight: 30; Layout.preferredWidth: 72; radius: 15
            color: hsArea.containsMouse ? shell.alpha(shell.raised, 0.95) : shell.alpha(shell.raised, 0.7)
            border.width: 1; border.color: shell.alpha(shell.border, 0.8)
            Text {
                anchors.centerIn: parent
                text: shell.tr("Hotspot")
                color: shell.text
                font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
            }
            MouseArea { id: hsArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: service.toggleHotspot() }
        }

        SettingsField {
            id: searchBox
            Layout.fillWidth: true
            implicitHeight: 30
            shell: netRoot.shell
            placeholderText: shell.tr("Search…")
        }
    }

    Text {
        visible: service.drawerStatus !== ""
        Layout.fillWidth: true
        text: service.drawerStatus
        color: shell.accent
        font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
        wrapMode: Text.WordWrap
    }

    // Scrollable Connected + Known + Available sections
    Flickable {
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.preferredHeight: Math.min(360, Math.max(120, netListCol.implicitHeight))
        contentHeight: netListCol.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

        ColumnLayout {
            id: netListCol
            width: parent.width
            spacing: 6

            // Connected section
            RowLayout {
                visible: netRoot.filteredConnected.length > 0
                Layout.fillWidth: true; spacing: 8
                Text {
                    text: shell.tr("Connected")
                    color: shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale); font.weight: Font.DemiBold
                }
                Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
            }

            Repeater {
                model: netRoot.filteredConnected
                delegate: Rectangle {
                    id: connCard
                    required property var modelData
                    readonly property string cardKey: "c:" + (modelData.uuid || modelData.name)
                    readonly property bool expanded: netRoot.expandedKey === cardKey
                    Layout.fillWidth: true
                    implicitHeight: connCol.implicitHeight + 14
                    radius: 10
                    color: shell.alpha(shell.raised, 0.65)
                    border.width: 1; border.color: shell.alpha(shell.accent, 0.35)

                    ColumnLayout {
                        id: connCol
                        anchors.fill: parent; anchors.margins: 8; spacing: 6

                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            IconImage {
                                name: connCard.modelData.kind === "wired" ? "network-wired-symbolic" : "network-wireless-signal-excellent-symbolic"
                                Layout.preferredWidth: 18; Layout.preferredHeight: 18; sourceSize: Qt.size(18, 18); color: shell.accent
                            }
                            ColumnLayout {
                                Layout.fillWidth: true; spacing: 1
                                Text {
                                    text: connCard.modelData.name || ""
                                    color: shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale); font.weight: Font.Medium
                                    elide: Text.ElideRight; Layout.fillWidth: true
                                }
                                Text {
                                    text: "↓ " + (connCard.modelData.rx || "0 B/s") + ", ↑ " + (connCard.modelData.tx || "0 B/s")
                                    color: shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                                }
                            }
                            Rectangle {
                                implicitWidth: discLbl.implicitWidth + 14; implicitHeight: 26; radius: 8
                                color: discArea.containsMouse ? shell.alpha(shell.border, 0.9) : shell.alpha(shell.panel, 0.8)
                                border.width: 1; border.color: shell.alpha(shell.border, 0.8)
                                Text { id: discLbl; anchors.centerIn: parent; text: shell.tr("Disconnect"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale) }
                                MouseArea {
                                    id: discArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: service.wifiDisconnect(connCard.modelData.uuid || "", connCard.modelData.name || "")
                                }
                            }
                            Rectangle {
                                Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 12
                                color: expArea.containsMouse ? shell.alpha(shell.border, 0.7) : "transparent"
                                IconImage {
                                    anchors.centerIn: parent
                                    name: connCard.expanded ? "go-up-symbolic" : "go-down-symbolic"
                                    width: 13; height: 13; sourceSize: Qt.size(13, 13); color: shell.dim
                                }
                                MouseArea {
                                    id: expArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: netRoot.expandedKey = connCard.expanded ? "" : connCard.cardKey
                                }
                            }
                        }

                        ColumnLayout {
                            visible: connCard.expanded
                            Layout.fillWidth: true; Layout.leftMargin: 26; spacing: 4
                            Text {
                                visible: (connCard.modelData.ip || "") !== ""
                                text: shell.tr("IPv4") + ": " + connCard.modelData.ip
                                color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                            }
                            Text {
                                visible: (connCard.modelData.speed || "") !== ""
                                text: shell.tr("Speed") + ": " + connCard.modelData.speed
                                color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                            }
                            Text {
                                visible: (connCard.modelData.mac || "") !== ""
                                text: "MAC: " + connCard.modelData.mac + " (" + (connCard.modelData.device || "") + ")"
                                color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                            }
                            RowLayout {
                                visible: connCard.modelData.kind === "wifi" && (connCard.modelData.uuid || "") !== ""
                                Layout.fillWidth: true; Layout.topMargin: 2; spacing: 8
                                Rectangle {
                                    readonly property bool autoOn: !!connCard.modelData.autoconnect
                                    Layout.preferredWidth: 36; Layout.preferredHeight: 20; radius: 10
                                    color: autoOn ? shell.accent : shell.alpha(shell.raised, 0.9)
                                    border.width: 1; border.color: autoOn ? shell.accent : shell.alpha(shell.border, 0.9)
                                    Rectangle {
                                        x: (!!connCard.modelData.autoconnect) ? 18 : 2; y: 2; width: 16; height: 16; radius: 8
                                        color: (!!connCard.modelData.autoconnect) ? shell.accentInk : shell.text
                                        Behavior on x { NumberAnimation { duration: 120 } }
                                    }
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: service.wifiSetAutoconnect(connCard.modelData.uuid || "", connCard.modelData.name || "", !connCard.modelData.autoconnect)
                                    }
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: shell.tr("Auto-connect")
                                    color: shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                                }
                                Rectangle {
                                    implicitWidth: connForgetLbl.implicitWidth + 12; implicitHeight: 24; radius: 7
                                    color: connForgetArea.containsMouse ? shell.alpha("#BF616A", 0.35) : shell.alpha(shell.panel, 0.8)
                                    border.width: 1; border.color: shell.alpha("#BF616A", 0.55)
                                    Text { id: connForgetLbl; anchors.centerIn: parent; text: shell.tr("Forget"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(10.5 * shell.textScale) }
                                    MouseArea {
                                        id: connForgetArea; anchors.fill: parent; hoverEnabled: true; enabled: !service.drawerBusy; cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            netRoot.expandedKey = ""
                                            service.wifiForget(connCard.modelData.uuid || "", connCard.modelData.name || "")
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Known networks section
            RowLayout {
                visible: netRoot.knownList.length > 0
                Layout.fillWidth: true; Layout.topMargin: 4; spacing: 8
                Text {
                    text: shell.tr("Known networks")
                    color: shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale); font.weight: Font.DemiBold
                }
                Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
            }

            Repeater {
                model: netRoot.knownList
                delegate: Rectangle {
                    id: knownCard
                    required property var modelData
                    readonly property string cardKey: "k:" + (modelData.uuid || modelData.ssid || "")
                    readonly property bool expanded: netRoot.expandedKey === cardKey
                    readonly property bool inRange: !!modelData.inRange
                    readonly property bool autoOn: !!modelData.autoconnect
                    Layout.fillWidth: true
                    implicitHeight: knownCol.implicitHeight + 12
                    radius: 10
                    color: knownHover.containsMouse ? shell.alpha(shell.accent, 0.14) : shell.alpha(shell.raised, 0.5)
                    border.width: 1; border.color: shell.alpha(shell.border, 0.5)

                    MouseArea { id: knownHover; anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.NoButton }

                    ColumnLayout {
                        id: knownCol
                        anchors.fill: parent; anchors.margins: 7; spacing: 6

                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            IconImage {
                                readonly property int sig: knownCard.modelData.signal || 0
                                name: !knownCard.inRange ? "network-wireless-offline-symbolic"
                                    : sig >= 75 ? "network-wireless-signal-excellent-symbolic"
                                    : sig >= 50 ? "network-wireless-signal-good-symbolic"
                                    : sig >= 25 ? "network-wireless-signal-ok-symbolic" : "network-wireless-signal-weak-symbolic"
                                Layout.preferredWidth: 17; Layout.preferredHeight: 17; sourceSize: Qt.size(17, 17)
                                color: knownCard.inRange ? shell.text : shell.dim
                            }
                            ColumnLayout {
                                Layout.fillWidth: true; spacing: 1
                                Text {
                                    Layout.fillWidth: true
                                    text: knownCard.modelData.ssid || ""
                                    color: knownCard.inRange ? shell.text : shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
                                    elide: Text.ElideRight
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: (knownCard.inRange ? ((knownCard.modelData.signal || 0) + "%") : shell.tr("Out of range"))
                                        + (knownCard.autoOn ? " · " + shell.tr("Auto-connect") : "")
                                    color: shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(10 * shell.textScale)
                                    elide: Text.ElideRight
                                }
                            }
                            Rectangle {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 20; radius: 10
                                color: knownCard.autoOn ? shell.accent : shell.alpha(shell.raised, 0.9)
                                border.width: 1; border.color: knownCard.autoOn ? shell.accent : shell.alpha(shell.border, 0.9)
                                Rectangle {
                                    x: knownCard.autoOn ? 18 : 2; y: 2; width: 16; height: 16; radius: 8
                                    color: knownCard.autoOn ? shell.accentInk : shell.text
                                    Behavior on x { NumberAnimation { duration: 120 } }
                                }
                                MouseArea {
                                    id: knownAutoArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: service.wifiSetAutoconnect(knownCard.modelData.uuid || "", knownCard.modelData.ssid || "", !knownCard.autoOn)
                                }
                                ToolTip.visible: knownAutoArea.containsMouse
                                ToolTip.text: shell.tr(knownCard.autoOn ? "Auto-connect: On" : "Auto-connect: Off")
                                ToolTip.delay: 400
                            }
                            Rectangle {
                                visible: knownCard.inRange
                                implicitWidth: kConnLbl.implicitWidth + 14; implicitHeight: 26; radius: 8
                                color: kcBtnArea.containsMouse ? shell.alpha(shell.accent, 0.35) : shell.alpha(shell.panel, 0.8)
                                border.width: 1; border.color: shell.alpha(shell.accent, 0.5)
                                Text { id: kConnLbl; anchors.centerIn: parent; text: shell.tr("Connect"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale) }
                                MouseArea {
                                    id: kcBtnArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        const m = knownCard.modelData
                                        netRoot.askSsid = ""
                                        service.wifiConnect(m.ssid || "", m.uuid || "", m.security || "psk", "")
                                    }
                                }
                            }
                            Rectangle {
                                Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 12
                                color: kExp.containsMouse ? shell.alpha(shell.border, 0.7) : "transparent"
                                IconImage {
                                    anchors.centerIn: parent
                                    name: knownCard.expanded ? "go-up-symbolic" : "go-down-symbolic"
                                    width: 13; height: 13; sourceSize: Qt.size(13, 13); color: shell.dim
                                }
                                MouseArea {
                                    id: kExp; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: netRoot.expandedKey = knownCard.expanded ? "" : knownCard.cardKey
                                }
                            }
                        }

                        RowLayout {
                            visible: knownCard.expanded
                            Layout.fillWidth: true; Layout.leftMargin: 25; spacing: 8
                            Text {
                                Layout.fillWidth: true
                                text: shell.tr("Auto-connect") + ": " + shell.tr(knownCard.autoOn ? "On" : "Off")
                                    + (knownCard.inRange ? " · " + ((knownCard.modelData.security || "open") === "open" ? shell.tr("Open") : (knownCard.modelData.security || "WPA").toUpperCase()) : "")
                                color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                                elide: Text.ElideRight
                            }
                            Rectangle {
                                visible: (knownCard.modelData.uuid || "") !== ""
                                implicitWidth: forgetLbl.implicitWidth + 12; implicitHeight: 24; radius: 7
                                color: forgetArea.containsMouse ? shell.alpha("#BF616A", 0.35) : shell.alpha(shell.panel, 0.8)
                                border.width: 1; border.color: shell.alpha("#BF616A", 0.55)
                                Text { id: forgetLbl; anchors.centerIn: parent; text: shell.tr("Forget"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(10.5 * shell.textScale) }
                                MouseArea {
                                    id: forgetArea; anchors.fill: parent; hoverEnabled: true; enabled: !service.drawerBusy; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        netRoot.expandedKey = ""
                                        service.wifiForget(knownCard.modelData.uuid || "", knownCard.modelData.ssid || "")
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Available section
            RowLayout {
                Layout.fillWidth: true; Layout.topMargin: 4; spacing: 8
                Text {
                    text: shell.tr("Available")
                    color: shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale); font.weight: Font.DemiBold
                }
                Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
            }

            Text {
                visible: netRoot.availableList.length === 0
                text: service.drawerBusy ? shell.tr("Scanning…") : shell.tr("No available Wi-Fi networks")
                color: shell.dim
                font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
            }

            Repeater {
                model: netRoot.availableList
                delegate: Rectangle {
                    id: availCard
                    required property var modelData
                    readonly property string cardKey: "a:" + (modelData.ssid || "")
                    readonly property bool expanded: netRoot.expandedKey === cardKey
                    readonly property bool asking: netRoot.askSsid === (modelData.ssid || "")
                    Layout.fillWidth: true
                    implicitHeight: availCol.implicitHeight + 12
                    radius: 10
                    color: availHover.containsMouse ? shell.alpha(shell.accent, 0.14) : shell.alpha(shell.raised, 0.5)
                    border.width: 1; border.color: availCard.asking ? shell.alpha(shell.accent, 0.7) : shell.alpha(shell.border, 0.5)

                    MouseArea { id: availHover; anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.NoButton }

                    ColumnLayout {
                        id: availCol
                        anchors.fill: parent; anchors.margins: 7; spacing: 6

                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            IconImage {
                                readonly property int sig: availCard.modelData.signal || 0
                                name: sig >= 75 ? "network-wireless-signal-excellent-symbolic"
                                    : sig >= 50 ? "network-wireless-signal-good-symbolic"
                                    : sig >= 25 ? "network-wireless-signal-ok-symbolic" : "network-wireless-signal-weak-symbolic"
                                Layout.preferredWidth: 17; Layout.preferredHeight: 17; sourceSize: Qt.size(17, 17); color: shell.text
                            }
                            Text {
                                Layout.fillWidth: true
                                text: availCard.modelData.ssid || ""
                                color: shell.text
                                font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
                                elide: Text.ElideRight
                            }
                            IconImage {
                                visible: (availCard.modelData.security || "open") !== "open"
                                name: "channel-secure-symbolic"
                                Layout.preferredWidth: 13; Layout.preferredHeight: 13; sourceSize: Qt.size(13, 13); color: shell.dim
                            }
                            Rectangle {
                                implicitWidth: connLbl.implicitWidth + 14; implicitHeight: 26; radius: 8
                                color: cBtnArea.containsMouse ? shell.alpha(shell.accent, 0.35) : shell.alpha(shell.panel, 0.8)
                                border.width: 1; border.color: shell.alpha(shell.accent, 0.5)
                                Text { id: connLbl; anchors.centerIn: parent; text: shell.tr("Connect"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale) }
                                MouseArea {
                                    id: cBtnArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        const m = availCard.modelData
                                        if (m.known || (m.security || "open") === "open") {
                                            netRoot.askSsid = ""
                                            service.wifiConnect(m.ssid || "", m.uuid || "", m.security || "open", "")
                                        } else if (m.security === "other") {
                                            shell.run("valkyrie-settings", "network")
                                            panelWin.close()
                                        } else {
                                            netRoot.askSsid = m.ssid || ""
                                            netRoot.askSec = m.security || "psk"
                                        }
                                    }
                                }
                            }
                            Rectangle {
                                Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 12
                                color: aExp.containsMouse ? shell.alpha(shell.border, 0.7) : "transparent"
                                IconImage {
                                    anchors.centerIn: parent
                                    name: availCard.expanded ? "go-up-symbolic" : "go-down-symbolic"
                                    width: 13; height: 13; sourceSize: Qt.size(13, 13); color: shell.dim
                                }
                                MouseArea {
                                    id: aExp; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: netRoot.expandedKey = availCard.expanded ? "" : availCard.cardKey
                                }
                            }
                        }

                        // Inline password prompt
                        RowLayout {
                            visible: availCard.asking
                            Layout.fillWidth: true; spacing: 6
                            SettingsField {
                                id: pwInput
                                Layout.fillWidth: true
                                shell: netRoot.shell
                                echoMode: TextInput.Password
                                placeholderText: shell.tr("Wi-Fi password")
                                onVisibleChanged: if (visible) { text = ""; forceActiveFocus() }
                                onAccepted: {
                                    service.wifiConnect(netRoot.askSsid, "", netRoot.askSec, text)
                                    netRoot.askSsid = ""
                                }
                            }
                            StoreButton {
                                shell: netRoot.shell
                                primary: true
                                text: shell.tr("Join")
                                onClicked: {
                                    service.wifiConnect(netRoot.askSsid, "", netRoot.askSec, pwInput.text)
                                    netRoot.askSsid = ""
                                }
                            }
                        }

                        Text {
                            visible: availCard.expanded
                            Layout.leftMargin: 25
                            text: shell.tr("Signal") + ": " + (availCard.modelData.signal || 0) + "% · "
                                + ((availCard.modelData.security || "open") === "open" ? shell.tr("Open") : (availCard.modelData.security || "WPA").toUpperCase())
                                + (availCard.modelData.known ? " · " + shell.tr("Saved") : "")
                            color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                        }
                    }
                }
            }
        }
    }
}
