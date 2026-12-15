import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// The battery icon's popup: the charge, the time left, and the power mode
// (power-profiles-daemon's Power saver / Balanced / Performance).
ColumnLayout {
    id: batteryRoot
    required property var shell
    required property var service
    required property var panelWin

    readonly property var info: JSON.parse(service.batteryJson || "{}")
    readonly property var modes: info.profiles || []
    readonly property int level: info.level || 0

    spacing: 12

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
            text: shell.tr("Battery")
            color: shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(15 * shell.textScale)
            font.weight: Font.DemiBold
            Layout.fillWidth: true
        }
        Rectangle {
            Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 14
            color: cfgArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent"
            IconImage { anchors.centerIn: parent; name: "emblem-system-symbolic"; width: 15; height: 15; sourceSize: Qt.size(15, 15); color: shell.text }
            MouseArea {
                id: cfgArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                onClicked: { shell.run("valkyrie-settings", "battery"); panelWin.close() }
            }
            ToolTip.visible: cfgArea.containsMouse; ToolTip.text: shell.tr("Battery settings"); ToolTip.delay: 450
        }
    }

    // The charge: a big number, a bar, what it is doing and how long it lasts.
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: chargeColumn.implicitHeight + 24
        radius: 14
        color: shell.alpha(shell.raised, 0.55)

        ColumnLayout {
            id: chargeColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            spacing: 8

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Text {
                    text: batteryRoot.info.present ? batteryRoot.level + "%" : "—"
                    color: shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(30 * shell.textScale)
                    font.weight: Font.Bold
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 1
                    Text {
                        Layout.fillWidth: true
                        text: batteryRoot.info.present ? shell.tr(batteryRoot.info.status || "")
                                                       : shell.tr("No battery found")
                        color: shell.text
                        elide: Text.ElideRight
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * shell.textScale)
                        font.weight: Font.DemiBold
                    }
                    Text {
                        Layout.fillWidth: true
                        visible: !!batteryRoot.info.time
                        text: batteryRoot.info.time || ""
                        color: shell.dim
                        elide: Text.ElideRight
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * shell.textScale)
                    }
                }
            }
            Rectangle {
                Layout.fillWidth: true
                visible: !!batteryRoot.info.present
                implicitHeight: 8
                radius: 4
                color: shell.alpha(shell.text, 0.12)
                Rectangle {
                    width: parent.width * Math.max(0, Math.min(100, batteryRoot.level)) / 100
                    height: parent.height
                    radius: 4
                    color: batteryRoot.info.status === "Charging" || batteryRoot.info.status === "Fully charged" ? shell.positive
                         : batteryRoot.level <= 15 ? "#BF616A" : shell.accent
                    Behavior on width { NumberAnimation { duration: 200 } }
                }
            }
            Text {
                Layout.fillWidth: true
                visible: batteryRoot.info.health !== undefined && batteryRoot.info.health !== null
                         || batteryRoot.info.watts !== undefined && batteryRoot.info.watts !== null
                text: [
                    batteryRoot.info.health != null ? shell.tr("Health") + " " + batteryRoot.info.health + "%" : "",
                    batteryRoot.info.watts != null ? batteryRoot.info.watts.toFixed(1) + " W" : "",
                ].filter(t => t !== "").join("  ·  ")
                color: shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(11 * shell.textScale)
            }
        }
    }

    // Power mode
    Text {
        text: shell.tr("Power mode")
        color: shell.dim
        font.family: "Inter"
        font.pixelSize: Math.round(12 * shell.textScale)
        font.weight: Font.DemiBold
    }
    Text {
        Layout.fillWidth: true
        visible: batteryRoot.modes.length === 0
        text: shell.tr("Power modes are not available (power-profiles-daemon is not running).")
        wrapMode: Text.WordWrap
        color: shell.dim
        font.family: "Inter"
        font.pixelSize: Math.round(12 * shell.textScale)
    }
    Repeater {
        model: batteryRoot.modes
        delegate: Rectangle {
            id: modeRow
            required property var modelData
            readonly property bool current: batteryRoot.info.profile === modelData.id
            Layout.fillWidth: true
            implicitHeight: 44
            radius: 12
            color: current ? shell.alpha(shell.accent, 0.22)
                 : modeArea.containsMouse ? shell.alpha(shell.raised, 0.9) : "transparent"
            border.width: current ? 1 : 0
            border.color: shell.alpha(shell.accent, 0.7)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 10
                IconImage {
                    name: modeRow.modelData.icon
                    Layout.preferredWidth: 18; Layout.preferredHeight: 18
                    sourceSize: Qt.size(18, 18)
                    color: modeRow.current ? shell.accent : shell.text
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    Text {
                        text: shell.tr(modeRow.modelData.name)
                        color: shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * shell.textScale)
                        font.weight: modeRow.current ? Font.DemiBold : Font.Normal
                    }
                    Text {
                        text: shell.tr(modeRow.modelData.id === "power-saver" ? "Longer battery life, slower"
                                     : modeRow.modelData.id === "performance" ? "Fastest, uses more power"
                                     : "Speed and battery life in balance")
                        color: shell.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(11 * shell.textScale)
                    }
                }
                IconImage {
                    visible: modeRow.current
                    name: "object-select-symbolic"
                    Layout.preferredWidth: 16; Layout.preferredHeight: 16
                    sourceSize: Qt.size(16, 16)
                    color: shell.accent
                }
            }
            MouseArea {
                id: modeArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: service.setProfile(modeRow.modelData.id)
            }
            Accessible.role: Accessible.RadioButton
            Accessible.name: shell.tr(modelData.name)
            Accessible.checked: current
        }
    }
}
