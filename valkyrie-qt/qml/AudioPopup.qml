import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Plasma-inspired Audio Volume tray popup: header (< Back, Audio Volume, Settings, Pin),
// Devices | Applications tabs, Output & Input default radio buttons, mute, smooth volume sliders,
// port menu, Test button, per-app stream controls, and "Raise maximum volume" (150%) footer toggle.
ColumnLayout {
    id: audioRoot
    required property var shell
    required property var service
    required property var panelWin

    property int tab: 0 // 0 = Devices, 1 = Applications

    readonly property var snap: JSON.parse(service.audioJson || "{}")
    readonly property var outputs: snap.outputs || []
    readonly property var inputs: snap.inputs || []
    readonly property var streams: snap.streams || []
    readonly property bool boost: !!snap.overamplification
    readonly property int maxVol: boost ? 150 : 100

    ValkyrieMenu { id: portMenu; shell: audioRoot.shell }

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
            text: shell.tr("Audio Volume")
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
                onClicked: { shell.run("valkyrie-settings", "sound"); if (!panelWin.pinned) panelWin.close() }
            }
            ToolTip.visible: cfgArea.containsMouse; ToolTip.text: shell.tr("Sound settings"); ToolTip.delay: 450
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

    // Tabs: Devices | Applications
    RowLayout {
        Layout.fillWidth: true
        spacing: 0
        Repeater {
            model: [shell.tr("Devices"), shell.tr("Applications")]
            delegate: Item {
                id: tabBtn
                required property int index
                required property string modelData
                readonly property bool active: audioRoot.tab === index
                Layout.fillWidth: true
                implicitHeight: 32

                Text {
                    anchors.centerIn: parent
                    text: tabBtn.modelData
                    color: tabBtn.active ? shell.text : shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
                    font.weight: tabBtn.active ? Font.DemiBold : Font.Normal
                }
                Rectangle {
                    anchors.bottom: parent.bottom; anchors.left: parent.left; anchors.right: parent.right
                    height: tabBtn.active ? 2 : 1
                    color: tabBtn.active ? shell.accent : shell.alpha(shell.border, 0.7)
                }
                MouseArea {
                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                    onClicked: audioRoot.tab = tabBtn.index
                }
            }
        }
    }

    // Main scrollable body
    Flickable {
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(340, Math.max(130, bodyCol.implicitHeight))
        contentHeight: bodyCol.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

        ColumnLayout {
            id: bodyCol
            width: parent.width
            spacing: 8

            // ---- Devices tab ----
            ColumnLayout {
                visible: audioRoot.tab === 0
                Layout.fillWidth: true
                spacing: 8

                // Output Devices
                RowLayout {
                    Layout.fillWidth: true; spacing: 8
                    Text { text: shell.tr("Output Devices"); color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale); font.weight: Font.DemiBold }
                    Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
                }

                Text {
                    visible: audioRoot.outputs.length === 0
                    text: shell.tr("No output devices found")
                    color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
                }

                Repeater {
                    model: audioRoot.outputs
                    delegate: Rectangle {
                        id: outCard
                        required property var modelData
                        property int liveLevel: modelData.volume !== undefined ? modelData.volume : 0
                        onModelDataChanged: if (!outSlider.settling) liveLevel = modelData.volume !== undefined ? modelData.volume : 0
                        Layout.fillWidth: true
                        implicitHeight: outCol.implicitHeight + 14
                        radius: 10
                        color: shell.alpha(shell.raised, modelData.default ? 0.72 : 0.48)
                        border.width: 1
                        border.color: modelData.default ? shell.alpha(shell.accent, 0.45) : shell.alpha(shell.border, 0.5)

                        ColumnLayout {
                            id: outCol
                            anchors.fill: parent; anchors.margins: 8; spacing: 6

                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                // Default radio circle
                                Rectangle {
                                    Layout.preferredWidth: 18; Layout.preferredHeight: 18; radius: 9
                                    color: "transparent"
                                    border.width: 2
                                    border.color: outCard.modelData.default ? shell.accent : shell.dim
                                    Rectangle {
                                        visible: !!outCard.modelData.default
                                        anchors.centerIn: parent; width: 8; height: 8; radius: 4; color: shell.accent
                                    }
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: service.setAudioDefault(false, outCard.modelData.name)
                                    }
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: outCard.modelData.description || outCard.modelData.name
                                    color: shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
                                    font.weight: outCard.modelData.default ? Font.Medium : Font.Normal
                                    elide: Text.ElideRight
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: service.setAudioDefault(false, outCard.modelData.name)
                                    }
                                }
                                Rectangle {
                                    visible: (outCard.modelData.ports || []).length > 1
                                    Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 12
                                    color: oMenuArea.containsMouse ? shell.alpha(shell.border, 0.8) : "transparent"
                                    IconImage { anchors.centerIn: parent; name: "view-more-symbolic"; width: 14; height: 14; sourceSize: Qt.size(14, 14); color: shell.dim }
                                    MouseArea {
                                        id: oMenuArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onClicked: (e) => {
                                            const ports = outCard.modelData.ports || []
                                            portMenu.show(ports.map(p => ({
                                                text: (p.name === outCard.modelData.active_port ? "✓ " : "   ") + p.description,
                                                run: () => service.setAudioPort(false, outCard.modelData.name, p.name)
                                            })), parent, e.x, e.y)
                                        }
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                LevelSlider {
                                    id: outSlider
                                    Layout.fillWidth: true
                                    shell: audioRoot.shell
                                    name: outCard.modelData.description || "Volume"
                                    iconName: outCard.modelData.muted || outCard.liveLevel === 0 ? "audio-volume-muted-symbolic"
                                        : outCard.liveLevel <= 33 ? "audio-volume-low-symbolic"
                                        : outCard.liveLevel <= 66 ? "audio-volume-medium-symbolic" : "audio-volume-high-symbolic"
                                    from: 0; to: audioRoot.maxVol
                                    level: Math.min(audioRoot.maxVol, outCard.liveLevel)
                                    onIconClicked: service.setAudioMute(false, outCard.modelData.name, !outCard.modelData.muted)
                                    onMoved: (v) => {
                                        outCard.liveLevel = v
                                        service.setAudioVolume(false, outCard.modelData.name, v)
                                    }
                                }
                                Text {
                                    Layout.preferredWidth: 38
                                    horizontalAlignment: Text.AlignRight
                                    text: outCard.liveLevel + "%"
                                    color: outCard.liveLevel > 100 ? "#EBCB8B" : shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
                                }
                                Rectangle {
                                    implicitWidth: testLbl.implicitWidth + 12; implicitHeight: 24; radius: 7
                                    color: testArea.containsMouse ? shell.alpha(shell.accent, 0.3) : shell.alpha(shell.panel, 0.8)
                                    border.width: 1; border.color: shell.alpha(shell.border, 0.8)
                                    Text { id: testLbl; anchors.centerIn: parent; text: shell.tr("Test"); color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale) }
                                    MouseArea {
                                        id: testArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onClicked: service.testAudio(outCard.modelData.name)
                                    }
                                }
                            }
                        }
                    }
                }

                // Input Devices
                RowLayout {
                    Layout.fillWidth: true; Layout.topMargin: 4; spacing: 8
                    Text { text: shell.tr("Input Devices"); color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale); font.weight: Font.DemiBold }
                    Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
                }

                Text {
                    visible: audioRoot.inputs.length === 0
                    text: shell.tr("No input devices found")
                    color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
                }

                Repeater {
                    model: audioRoot.inputs
                    delegate: Rectangle {
                        id: inCard
                        required property var modelData
                        property int liveLevel: modelData.volume !== undefined ? modelData.volume : 0
                        onModelDataChanged: if (!inSlider.settling) liveLevel = modelData.volume !== undefined ? modelData.volume : 0
                        Layout.fillWidth: true
                        implicitHeight: inCol.implicitHeight + 14
                        radius: 10
                        color: shell.alpha(shell.raised, modelData.default ? 0.72 : 0.48)
                        border.width: 1
                        border.color: modelData.default ? shell.alpha(shell.accent, 0.45) : shell.alpha(shell.border, 0.5)

                        ColumnLayout {
                            id: inCol
                            anchors.fill: parent; anchors.margins: 8; spacing: 6

                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                Rectangle {
                                    Layout.preferredWidth: 18; Layout.preferredHeight: 18; radius: 9
                                    color: "transparent"
                                    border.width: 2
                                    border.color: inCard.modelData.default ? shell.accent : shell.dim
                                    Rectangle {
                                        visible: !!inCard.modelData.default
                                        anchors.centerIn: parent; width: 8; height: 8; radius: 4; color: shell.accent
                                    }
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: service.setAudioDefault(true, inCard.modelData.name)
                                    }
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: inCard.modelData.description || inCard.modelData.name
                                    color: shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale)
                                    font.weight: inCard.modelData.default ? Font.Medium : Font.Normal
                                    elide: Text.ElideRight
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: service.setAudioDefault(true, inCard.modelData.name)
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                LevelSlider {
                                    id: inSlider
                                    Layout.fillWidth: true
                                    shell: audioRoot.shell
                                    name: inCard.modelData.description || "Microphone"
                                    iconName: inCard.modelData.muted ? "microphone-sensitivity-muted-symbolic" : "audio-input-microphone-symbolic"
                                    from: 0; to: audioRoot.maxVol
                                    level: Math.min(audioRoot.maxVol, inCard.liveLevel)
                                    onIconClicked: service.setAudioMute(true, inCard.modelData.name, !inCard.modelData.muted)
                                    onMoved: (v) => {
                                        inCard.liveLevel = v
                                        service.setAudioVolume(true, inCard.modelData.name, v)
                                    }
                                }
                                Text {
                                    Layout.preferredWidth: 38
                                    horizontalAlignment: Text.AlignRight
                                    text: inCard.liveLevel + "%"
                                    color: inCard.liveLevel > 100 ? "#EBCB8B" : shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
                                }
                            }
                        }
                    }
                }
            }

            // ---- Applications tab ----
            ColumnLayout {
                visible: audioRoot.tab === 1
                Layout.fillWidth: true
                spacing: 8

                Text {
                    visible: audioRoot.streams.length === 0
                    Layout.fillWidth: true
                    Layout.topMargin: 18
                    horizontalAlignment: Text.AlignHCenter
                    text: shell.tr("No applications are currently playing or recording audio")
                    color: shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
                    wrapMode: Text.WordWrap
                }

                Repeater {
                    model: audioRoot.streams
                    delegate: Rectangle {
                        id: stCard
                        required property var modelData
                        property int liveLevel: modelData.volume !== undefined ? modelData.volume : 100
                        onModelDataChanged: if (!stSlider.settling) liveLevel = modelData.volume !== undefined ? modelData.volume : 100
                        Layout.fillWidth: true
                        implicitHeight: stCol.implicitHeight + 14
                        radius: 10
                        color: shell.alpha(shell.raised, 0.58)
                        border.width: 1; border.color: shell.alpha(shell.border, 0.6)

                        ColumnLayout {
                            id: stCol
                            anchors.fill: parent; anchors.margins: 8; spacing: 6

                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                IconImage {
                                    name: stCard.modelData.icon || "multimedia-volume-control-symbolic"
                                    Layout.preferredWidth: 18; Layout.preferredHeight: 18; sourceSize: Qt.size(18, 18)
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true; spacing: 0
                                    Text {
                                        text: stCard.modelData.name || "Application"
                                        color: shell.text; font.family: "Inter"; font.pixelSize: Math.round(13 * shell.textScale); font.weight: Font.Medium
                                        elide: Text.ElideRight; Layout.fillWidth: true
                                    }
                                    Text {
                                        visible: (stCard.modelData.media || "") !== ""
                                        text: stCard.modelData.media || ""
                                        color: shell.dim; font.family: "Inter"; font.pixelSize: Math.round(11 * shell.textScale)
                                        elide: Text.ElideRight; Layout.fillWidth: true
                                    }
                                }
                                // Route stream to another device
                                Rectangle {
                                    visible: (stCard.modelData.recording ? audioRoot.inputs.length : audioRoot.outputs.length) > 1
                                    Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 12
                                    color: moveArea.containsMouse ? shell.alpha(shell.border, 0.8) : "transparent"
                                    IconImage { anchors.centerIn: parent; name: "view-more-symbolic"; width: 14; height: 14; sourceSize: Qt.size(14, 14); color: shell.dim }
                                    MouseArea {
                                        id: moveArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onClicked: (e) => {
                                            const devs = stCard.modelData.recording ? audioRoot.inputs : audioRoot.outputs
                                            portMenu.show(devs.map(d => ({
                                                text: (d.index === stCard.modelData.device_index ? "✓ " : "   ") + d.description,
                                                run: () => service.moveStream(!!stCard.modelData.recording, stCard.modelData.index, d.name)
                                            })), parent, e.x, e.y)
                                        }
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true; spacing: 8
                                LevelSlider {
                                    id: stSlider
                                    Layout.fillWidth: true
                                    shell: audioRoot.shell
                                    name: stCard.modelData.name || "Application"
                                    iconName: stCard.modelData.muted ? "audio-volume-muted-symbolic" : "audio-volume-high-symbolic"
                                    from: 0; to: audioRoot.maxVol
                                    level: Math.min(audioRoot.maxVol, stCard.liveLevel)
                                    onIconClicked: service.setStreamMute(!!stCard.modelData.recording, stCard.modelData.index, !stCard.modelData.muted)
                                    onMoved: (v) => {
                                        stCard.liveLevel = v
                                        service.setStreamVolume(!!stCard.modelData.recording, stCard.modelData.index, v)
                                    }
                                }
                                Text {
                                    Layout.preferredWidth: 38
                                    horizontalAlignment: Text.AlignRight
                                    text: stCard.liveLevel + "%"
                                    color: stCard.liveLevel > 100 ? "#EBCB8B" : shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Footer: Raise maximum volume toggle (100% -> 150%)
    Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: shell.alpha(shell.border, 0.7) }
    RowLayout {
        Layout.fillWidth: true; spacing: 10
        Rectangle {
            Layout.preferredWidth: 36; Layout.preferredHeight: 20; radius: 10
            color: audioRoot.boost ? shell.accent : shell.alpha(shell.raised, 0.9)
            border.width: 1; border.color: audioRoot.boost ? shell.accent : shell.alpha(shell.border, 0.9)
            Rectangle {
                x: audioRoot.boost ? 18 : 2; y: 2; width: 16; height: 16; radius: 8
                color: audioRoot.boost ? shell.accentInk : shell.text
                Behavior on x { NumberAnimation { duration: 120 } }
            }
            MouseArea {
                anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                onClicked: service.setOveramplification(!audioRoot.boost)
            }
        }
        Text {
            Layout.fillWidth: true
            text: shell.tr("Raise maximum volume")
            color: shell.text
            font.family: "Inter"; font.pixelSize: Math.round(12 * shell.textScale)
        }
    }
}
