import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import org.kde.layershell as LayerShell
import Valkyrie

// Performance overlay (Super+H): CPU & GPU sparklines, memory bar, radios, volume, Instant Replay
// and Game Mode. Floats in the top-right without taking keyboard focus from games.
Window {
    id: win
    width: 268
    height: Math.max(360, content.implicitHeight + 28)
    color: "transparent"
    visible: true

    LayerShell.Window.scope: "valkyrie-hud"
    LayerShell.Window.layer: LayerShell.Window.LayerTop
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorRight
    LayerShell.Window.margins.top: 12
    LayerShell.Window.margins.right: 12
    LayerShell.Window.exclusionZone: 0
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    Shell { id: look }
    HudModel {
        id: hud
        onClosingChanged: if (closing) Qt.quit()
        onCpuPointsChanged: cpuSpark.requestPaint()
        onGpuPointsChanged: gpuSpark.requestPaint()
    }

    function tr(text) { return look.tr(text) }

    Timer { interval: 2000; running: true; repeat: true; onTriggered: { hud.tick(); look.reload() } }

    component HudToggle: Rectangle {
        id: btn
        property string text: ""
        property bool active: false
        property bool enabledBtn: true
        signal clicked()

        Layout.fillWidth: true
        implicitHeight: 32
        radius: 10
        opacity: enabledBtn ? 1 : 0.55
        color: active ? look.alpha(look.accent, 0.25)
            : btnArea.containsMouse && enabledBtn ? look.alpha(look.raised, 0.95)
            : look.alpha(look.raised, 0.72)
        border.width: 1
        border.color: active ? look.accent : look.alpha(look.border, 0.9)

        Text {
            anchors.centerIn: parent
            width: parent.width - 14
            horizontalAlignment: Text.AlignHCenter
            text: btn.text
            color: btn.active ? look.accent : look.text
            font.family: "Inter"
            font.pixelSize: Math.round(12 * look.textScale)
            font.weight: Font.DemiBold
            elide: Text.ElideRight
        }
        MouseArea {
            id: btnArea
            anchors.fill: parent
            hoverEnabled: true
            enabled: btn.enabledBtn
            cursorShape: Qt.PointingHandCursor
            onClicked: btn.clicked()
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: 16
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)

        ColumnLayout {
            id: content
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 14
            spacing: 8

            // Header: title, 3 accent swatches, close button
            RowLayout {
                Layout.fillWidth: true
                spacing: 6

                Text {
                    Layout.fillWidth: true
                    text: win.tr("Performance")
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(14 * look.textScale)
                    font.weight: Font.Bold
                }

                Repeater {
                    model: [
                        { id: "ice", hex: "#88C0D0" },
                        { id: "amber", hex: "#EBCB8B" },
                        { id: "crimson", hex: "#BF616A" },
                    ]
                    delegate: Rectangle {
                        id: swatch
                        required property var modelData
                        Layout.preferredWidth: 14
                        Layout.preferredHeight: 14
                        radius: 7
                        color: modelData.hex
                        border.width: hud.accentName === modelData.id ? 2 : 0
                        border.color: look.text
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                hud.setMood(swatch.modelData.id)
                                look.reload()
                            }
                        }
                    }
                }

                Rectangle {
                    Layout.preferredWidth: 24
                    Layout.preferredHeight: 24
                    radius: 12
                    color: closeArea.containsMouse ? "#BF616A" : "transparent"
                    IconImage {
                        anchors.centerIn: parent
                        name: "window-close-symbolic"
                        width: 14; height: 14
                        sourceSize: Qt.size(14, 14)
                        color: closeArea.containsMouse ? "#ECEFF4" : look.text
                    }
                    MouseArea {
                        id: closeArea
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: Qt.quit()
                    }
                    ToolTip.visible: closeArea.containsMouse
                    ToolTip.text: win.tr("Close (Super+H)")
                }
            }

            // CPU sparkline card
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 62
                radius: 10
                color: look.alpha(look.panel, 0.85)
                border.width: 1
                border.color: look.alpha(look.border, 0.8)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 4
                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            Layout.fillWidth: true
                            text: win.tr("PROCESSOR")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(10 * look.textScale)
                            font.weight: Font.Bold
                        }
                        Text {
                            text: hud.cpuText
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                            font.weight: Font.DemiBold
                        }
                    }
                    Canvas {
                        id: cpuSpark
                        Layout.fillWidth: true
                        Layout.preferredHeight: 28
                        onPaint: {
                            const ctx = getContext("2d")
                            ctx.clearRect(0, 0, width, height)
                            const pts = JSON.parse(hud.cpuPoints || "[]")
                            if (pts.length < 2) return
                            ctx.strokeStyle = look.accent
                            ctx.lineWidth = 2
                            ctx.beginPath()
                            const step = width / 29
                            const first = 30 - pts.length
                            for (let i = 0; i < pts.length; i++) {
                                const x = (first + i) * step
                                const y = height - 2 - Math.min(100, pts[i]) / 100 * (height - 4)
                                if (i === 0) ctx.moveTo(x, y)
                                else ctx.lineTo(x, y)
                            }
                            ctx.stroke()
                        }
                    }
                }
            }

            // GPU temp sparkline card
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 62
                radius: 10
                color: look.alpha(look.panel, 0.85)
                border.width: 1
                border.color: look.alpha(look.border, 0.8)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 4
                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            Layout.fillWidth: true
                            text: win.tr("GRAPHICS TEMPERATURE")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(10 * look.textScale)
                            font.weight: Font.Bold
                        }
                        Text {
                            text: hud.gpuText
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                            font.weight: Font.DemiBold
                        }
                    }
                    Canvas {
                        id: gpuSpark
                        Layout.fillWidth: true
                        Layout.preferredHeight: 28
                        onPaint: {
                            const ctx = getContext("2d")
                            ctx.clearRect(0, 0, width, height)
                            const pts = JSON.parse(hud.gpuPoints || "[]")
                            if (pts.length < 2) return
                            ctx.strokeStyle = look.accent
                            ctx.lineWidth = 2
                            ctx.beginPath()
                            const step = width / 29
                            const first = 30 - pts.length
                            for (let i = 0; i < pts.length; i++) {
                                const x = (first + i) * step
                                const y = height - 2 - Math.min(100, pts[i]) / 100 * (height - 4)
                                if (i === 0) ctx.moveTo(x, y)
                                else ctx.lineTo(x, y)
                            }
                            ctx.stroke()
                        }
                    }
                }
            }

            // Memory card
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 54
                radius: 10
                color: look.alpha(look.panel, 0.85)
                border.width: 1
                border.color: look.alpha(look.border, 0.8)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 5
                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            Layout.fillWidth: true
                            text: win.tr("MEMORY")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(10 * look.textScale)
                            font.weight: Font.Bold
                        }
                        Text {
                            text: hud.memText
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                            font.weight: Font.DemiBold
                        }
                    }
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 6
                        radius: 3
                        color: look.alpha(look.raised, 0.9)
                        Rectangle {
                            width: parent.width * Math.max(0, Math.min(1, hud.memFraction))
                            height: parent.height
                            radius: 3
                            color: look.accent
                        }
                    }
                }
            }

            // Wi-Fi and Bluetooth
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                HudToggle {
                    text: hud.wifiLabel
                    active: hud.wifiOn
                    enabledBtn: hud.wifiAvailable
                    onClicked: hud.toggleWifi()
                }
                HudToggle {
                    text: hud.btLabel
                    active: hud.btOn
                    enabledBtn: hud.btAvailable
                    onClicked: hud.toggleBluetooth()
                }
            }

            // Audio sink + volume slider
            Text {
                Layout.fillWidth: true
                text: hud.sinkLabel
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(11 * look.textScale)
                elide: Text.ElideRight
            }

            Slider {
                id: volSlider
                Layout.fillWidth: true
                from: 0
                to: 100
                stepSize: 1
                enabled: hud.volumeAvailable
                value: pressed ? value : hud.volumeLevel
                onMoved: hud.changeVolume(Math.round(value))
                background: Rectangle {
                    x: volSlider.leftPadding
                    y: volSlider.topPadding + volSlider.availableHeight / 2 - height / 2
                    width: volSlider.availableWidth
                    height: 5
                    radius: 3
                    color: look.border
                    Rectangle {
                        width: volSlider.visualPosition * parent.width
                        height: parent.height
                        radius: 3
                        color: look.accent
                    }
                }
                handle: Rectangle {
                    x: volSlider.leftPadding + volSlider.visualPosition * (volSlider.availableWidth - width)
                    y: volSlider.topPadding + volSlider.availableHeight / 2 - height / 2
                    width: 14; height: 14; radius: 7
                    color: look.accent
                }
            }

            // Instant Replay + Save last 60s
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                HudToggle {
                    text: hud.replayOn ? win.tr("Instant Replay: on") : win.tr("Instant Replay: off")
                    active: hud.replayOn
                    enabledBtn: !hud.replayBusy
                    onClicked: hud.toggleReplay()
                }
                Rectangle {
                    Layout.preferredWidth: 34
                    Layout.preferredHeight: 32
                    radius: 10
                    opacity: hud.replayOn ? 1 : 0.45
                    color: saveArea.containsMouse && hud.replayOn ? look.alpha(look.accent, 0.25) : look.alpha(look.raised, 0.72)
                    border.width: 1
                    border.color: look.alpha(look.border, 0.9)
                    IconImage {
                        anchors.centerIn: parent
                        name: "document-save-symbolic"
                        width: 16; height: 16
                        sourceSize: Qt.size(16, 16)
                        color: look.text
                    }
                    MouseArea {
                        id: saveArea
                        anchors.fill: parent
                        hoverEnabled: true
                        enabled: hud.replayOn
                        cursorShape: Qt.PointingHandCursor
                        onClicked: hud.saveReplay()
                    }
                    ToolTip.visible: saveArea.containsMouse
                    ToolTip.text: win.tr("Save the last 60 seconds")
                }
            }

            // Game Mode
            HudToggle {
                text: hud.gameModeOn ? win.tr("Game Mode: on") : win.tr("Game Mode: off")
                active: hud.gameModeOn
                onClicked: hud.toggleGameMode()
            }
        }
    }
}
