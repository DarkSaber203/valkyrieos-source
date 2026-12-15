import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Plasma-inspired Bluetooth tray popup: header (< Back, Bluetooth, Scan, Settings, Pin),
// Adapter Power / Discoverable / Search toolbar, Connected devices (icon, battery %, Disconnect,
// details + Forget), and Paired & Available devices (Connect / Pair, Forget).
ColumnLayout {
    id: btRoot
    required property var shell
    required property var service
    required property var panelWin
    property bool btAvailable: false
    property bool btOn: false
    property string expandedKey: ""

    readonly property var allDevices: JSON.parse(service.btList || "[]")
    readonly property string query: searchBox.text.trim().toLowerCase()
    readonly property var connectedList: allDevices.filter(d =>
        !!d.connected && (query === "" || (d.name || "").toLowerCase().includes(query) || (d.address || "").toLowerCase().includes(query))
    )
    readonly property var otherList: allDevices.filter(d =>
        !d.connected && (query === "" || (d.name || "").toLowerCase().includes(query) || (d.address || "").toLowerCase().includes(query))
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
            text: shell.tr("Bluetooth")
            color: shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(15 * shell.textScale)
            font.weight: Font.DemiBold
            Layout.fillWidth: true
        }

        Rectangle {
            visible: btRoot.btAvailable && btRoot.btOn
            Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 14
            color: scanArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent"
            IconImage {
                anchors.centerIn: parent
                name: "view-refresh-symbolic"
                width: 15; height: 15; sourceSize: Qt.size(15, 15)
                color: service.drawerBusy ? shell.accent : shell.text
            }
            MouseArea {
                id: scanArea; anchors.fill: parent; hoverEnabled: true
                enabled: !service.drawerBusy
                cursorShape: Qt.PointingHandCursor
                onClicked: service.loadBluetooth(true)
            }
            ToolTip.visible: scanArea.containsMouse; ToolTip.text: shell.tr("Scan for devices"); ToolTip.delay: 450
        }

        Rectangle {
            Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 14
            color: cfgArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent"
            IconImage { anchors.centerIn: parent; name: "emblem-system-symbolic"; width: 15; height: 15; sourceSize: Qt.size(15, 15); color: shell.text }
            MouseArea {
                id: cfgArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                onClicked: { shell.run("valkyrie-settings", "bluetooth"); if (!panelWin.pinned) panelWin.close() }
            }
            ToolTip.visible: cfgArea.containsMouse; ToolTip.text: shell.tr("Bluetooth settings"); ToolTip.delay: 450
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

    // Quick toggle toolbar: Power, Discoverable ("Visible"), Search
    RowLayout {
        visible: btRoot.btAvailable
        Layout.fillWidth: true
        spacing: 6

        // Bluetooth power toggle pill
        Rectangle {
            Layout.preferredHeight: 30; Layout.preferredWidth: 50; radius: 15
            color: btRoot.btOn ? shell.alpha(shell.accent, 0.28) : shell.alpha(shell.raised, 0.8)
            border.width: 1
            border.color: btRoot.btOn ? shell.alpha(shell.accent, 0.75) : shell.alpha(shell.border, 0.8)
            IconImage {
                anchors.centerIn: parent
                name: btRoot.btOn ? "bluetooth-active-symbolic" : "bluetooth-disabled-symbolic"
                width: 16; height: 16; sourceSize: Qt.size(16, 16)
                color: btRoot.btOn ? shell.accent : shell.dim
            }
            MouseArea {
                id: btSw; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                onClicked: service.toggle("bluetooth")
            }
            ToolTip.visible: btSw.containsMouse; ToolTip.text: shell.tr(btRoot.btOn ? "Turn Bluetooth off" : "Turn Bluetooth on"); ToolTip.delay: 400
        }

        // Discoverable pill
        Rectangle {
            enabled: btRoot.btOn
            opacity: btRoot.btOn ? 1 : 0.45
            Layout.preferredHeight: 30; Layout.preferredWidth: visLbl.implicitWidth + 24; radius: 15
            color: service.btDiscoverable ? shell.alpha(shell.accent, 0.28)
                 : (visArea.containsMouse ? shell.alpha(shell.raised, 0.95) : shell.alpha(shell.raised, 0.7))
            border.width: 1
            border.color: service.btDiscoverable ? shell.alpha(shell.accent, 0.75) : shell.alpha(shell.border, 0.8)
            Text {
                id: visLbl
                anchors.centerIn: parent
                text: shell.tr("Visible")
                color: service.btDiscoverable ? shell.accent : shell.text
                font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
            }
            MouseArea {
                id: visArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                onClicked: service.btSetDiscoverable(!service.btDiscoverable)
            }
            ToolTip.visible: visArea.containsMouse; ToolTip.text: shell.tr("Make this computer visible to nearby Bluetooth devices"); ToolTip.delay: 400
        }

        SettingsField {
            id: searchBox
            Layout.fillWidth: true
            implicitHeight: 30
            shell: btRoot.shell
            enabled: btRoot.btOn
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

    // Empty state when no hardware exists
    ColumnLayout {
        visible: !btRoot.btAvailable
        Layout.fillWidth: true
        Layout.topMargin: 12
        Layout.bottomMargin: 12
        spacing: 8
        IconImage {
            Layout.alignment: Qt.AlignHCenter
            Layout.preferredWidth: 32; Layout.preferredHeight: 32; sourceSize: Qt.size(32, 32)
            name: "bluetooth-disabled-symbolic"
            color: shell.dim
        }
        Text {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            text: shell.tr("No Bluetooth adapter found")
            color: shell.dim
            font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
        }
    }

    // Disabled state when adapter is powered off
    ColumnLayout {
        visible: btRoot.btAvailable && !btRoot.btOn
        Layout.fillWidth: true
        Layout.topMargin: 12
        Layout.bottomMargin: 12
        spacing: 10
        IconImage {
            Layout.alignment: Qt.AlignHCenter
            Layout.preferredWidth: 32; Layout.preferredHeight: 32; sourceSize: Qt.size(32, 32)
            name: "bluetooth-disabled-symbolic"
            color: shell.dim
        }
        Text {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            text: shell.tr("Bluetooth is turned off")
            color: shell.dim
            font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
        }
        StoreButton {
            Layout.alignment: Qt.AlignHCenter
            shell: btRoot.shell
            primary: true
            text: shell.tr("Turn Bluetooth On")
            onClicked: service.toggle("bluetooth")
        }
    }

    // Scrollable Connected + Paired/Available device lists
    Flickable {
        visible: btRoot.btAvailable && btRoot.btOn
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.preferredHeight: Math.min(360, Math.max(110, btListCol.implicitHeight))
        contentHeight: btListCol.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

        ColumnLayout {
            id: btListCol
            width: parent.width
            spacing: 6

            // Connected section
            RowLayout {
                visible: btRoot.connectedList.length > 0
                Layout.fillWidth: true; spacing: 8
                Text {
                    text: shell.tr("Connected")
                    color: shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale); font.weight: Font.DemiBold
                }
                Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
            }

            Repeater {
                model: btRoot.connectedList
                delegate: Rectangle {
                    id: connCard
                    required property var modelData
                    readonly property string cardKey: "c:" + (modelData.address || "")
                    readonly property bool expanded: btRoot.expandedKey === cardKey
                    readonly property bool hasBattery: modelData.battery !== undefined && modelData.battery !== null && modelData.battery >= 0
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
                                name: connCard.modelData.icon || "bluetooth-active-symbolic"
                                Layout.preferredWidth: 18; Layout.preferredHeight: 18; sourceSize: Qt.size(18, 18); color: shell.accent
                            }
                            ColumnLayout {
                                Layout.fillWidth: true; spacing: 1
                                Text {
                                    text: connCard.modelData.name || connCard.modelData.address || ""
                                    color: shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale); font.weight: Font.Medium
                                    elide: Text.ElideRight; Layout.fillWidth: true
                                }
                                Text {
                                    text: connCard.hasBattery
                                        ? (shell.tr("Connected") + " · " + shell.tr("Battery") + " " + connCard.modelData.battery + "%")
                                        : shell.tr("Connected")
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
                                    id: discArea; anchors.fill: parent; hoverEnabled: true
                                    enabled: !service.drawerBusy
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: service.btToggle(connCard.modelData.address || "", false, true)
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
                                    onClicked: btRoot.expandedKey = connCard.expanded ? "" : connCard.cardKey
                                }
                            }
                        }

                        RowLayout {
                            visible: connCard.expanded
                            Layout.fillWidth: true; Layout.leftMargin: 26; spacing: 8
                            Text {
                                Layout.fillWidth: true
                                text: connCard.modelData.address || ""
                                color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                            }
                            Rectangle {
                                implicitWidth: forgetConnLbl.implicitWidth + 12; implicitHeight: 24; radius: 7
                                color: forgetConnArea.containsMouse ? shell.alpha("#BF616A", 0.35) : shell.alpha(shell.panel, 0.8)
                                border.width: 1; border.color: shell.alpha("#BF616A", 0.55)
                                Text { id: forgetConnLbl; anchors.centerIn: parent; text: shell.tr("Forget"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(10.5 * shell.textScale) }
                                MouseArea {
                                    id: forgetConnArea; anchors.fill: parent; hoverEnabled: true
                                    enabled: !service.drawerBusy
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        btRoot.expandedKey = ""
                                        service.btRemove(connCard.modelData.address || "")
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Paired & Available section
            RowLayout {
                Layout.fillWidth: true; Layout.topMargin: btRoot.connectedList.length > 0 ? 4 : 0; spacing: 8
                Text {
                    text: shell.tr("Available Devices")
                    color: shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale); font.weight: Font.DemiBold
                }
                Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
            }

            Text {
                visible: btRoot.otherList.length === 0
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                text: service.drawerBusy ? shell.tr("Scanning for nearby Bluetooth devices…")
                    : shell.tr("No other Bluetooth devices found. Put a device in pairing mode and click Scan.")
                color: shell.dim
                font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
            }

            Repeater {
                model: btRoot.otherList
                delegate: Rectangle {
                    id: devCard
                    required property var modelData
                    readonly property string cardKey: "a:" + (modelData.address || "")
                    readonly property bool expanded: btRoot.expandedKey === cardKey
                    Layout.fillWidth: true
                    implicitHeight: devCol.implicitHeight + 12
                    radius: 10
                    color: devHover.containsMouse ? shell.alpha(shell.accent, 0.14) : shell.alpha(shell.raised, 0.5)
                    border.width: 1; border.color: shell.alpha(shell.border, 0.5)

                    MouseArea { id: devHover; anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.NoButton }

                    ColumnLayout {
                        id: devCol
                        anchors.fill: parent; anchors.margins: 7; spacing: 6

                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            IconImage {
                                name: devCard.modelData.icon || "bluetooth-active-symbolic"
                                Layout.preferredWidth: 17; Layout.preferredHeight: 17; sourceSize: Qt.size(17, 17); color: shell.text
                            }
                            ColumnLayout {
                                Layout.fillWidth: true; spacing: 1
                                Text {
                                    Layout.fillWidth: true
                                    text: devCard.modelData.name || devCard.modelData.address || ""
                                    color: shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
                                    elide: Text.ElideRight
                                }
                                Text {
                                    visible: !!devCard.modelData.paired
                                    text: shell.tr("Paired")
                                    color: shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(10.5 * shell.textScale)
                                }
                            }
                            Rectangle {
                                implicitWidth: connBtnLbl.implicitWidth + 14; implicitHeight: 26; radius: 8
                                color: cBtnArea.containsMouse ? shell.alpha(shell.accent, 0.35) : shell.alpha(shell.panel, 0.8)
                                border.width: 1; border.color: shell.alpha(shell.accent, 0.5)
                                Text {
                                    id: connBtnLbl
                                    anchors.centerIn: parent
                                    text: shell.tr(devCard.modelData.paired ? "Connect" : "Pair")
                                    color: shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                                }
                                MouseArea {
                                    id: cBtnArea; anchors.fill: parent; hoverEnabled: true
                                    enabled: !service.drawerBusy
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: service.btToggle(devCard.modelData.address || "", true, !!devCard.modelData.paired)
                                }
                            }
                            Rectangle {
                                Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 12
                                color: devExpArea.containsMouse ? shell.alpha(shell.border, 0.7) : "transparent"
                                IconImage {
                                    anchors.centerIn: parent
                                    name: devCard.expanded ? "go-up-symbolic" : "go-down-symbolic"
                                    width: 13; height: 13; sourceSize: Qt.size(13, 13); color: shell.dim
                                }
                                MouseArea {
                                    id: devExpArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: btRoot.expandedKey = devCard.expanded ? "" : devCard.cardKey
                                }
                            }
                        }

                        RowLayout {
                            visible: devCard.expanded
                            Layout.fillWidth: true; Layout.leftMargin: 25; spacing: 8
                            Text {
                                Layout.fillWidth: true
                                text: devCard.modelData.address || ""
                                color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                            }
                            Rectangle {
                                visible: !!devCard.modelData.paired
                                implicitWidth: forgetDevLbl.implicitWidth + 12; implicitHeight: 24; radius: 7
                                color: forgetDevArea.containsMouse ? shell.alpha("#BF616A", 0.35) : shell.alpha(shell.panel, 0.8)
                                border.width: 1; border.color: shell.alpha("#BF616A", 0.55)
                                Text { id: forgetDevLbl; anchors.centerIn: parent; text: shell.tr("Forget"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(10.5 * shell.textScale) }
                                MouseArea {
                                    id: forgetDevArea; anchors.fill: parent; hoverEnabled: true
                                    enabled: !service.drawerBusy
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        btRoot.expandedKey = ""
                                        service.btRemove(devCard.modelData.address || "")
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
