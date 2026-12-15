import Quickshell
import Quickshell.Io
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

PanelWindow {
    id: hud
    required property var shellRoot

    anchors {
        top: true
        right: true
    }
    margins {
        top: 52
        right: 14
    }
    implicitWidth: 268
    implicitHeight: 500
    color: "transparent"

    property real volume: 0.65
    property bool replayOn: false

    Process {
        id: volProc
        command: ["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", Math.round(hud.volume * 100) + "%"]
    }
    Process {
        id: wifiToggleProc
        command: ["bash", hud.shellRoot.shellDir + "/scripts/net-bt-audio.sh", "wifi-toggle"]
    }
    Process {
        id: btToggleProc
        command: ["bash", hud.shellRoot.shellDir + "/scripts/net-bt-audio.sh", "bt-toggle"]
    }
    Process {
        id: replayToggleProc
        command: ["bash", hud.shellRoot.shellDir + "/scripts/replay.sh", "toggle"]
    }
    Process {
        id: moodProc
        property string moodName: "ice"
        command: ["bash", hud.shellRoot.shellDir + "/scripts/set-mood.sh", moodName]
    }

    Rectangle {
        anchors.fill: parent
        radius: 16
        color: Theme.obsidian
        border.width: 1
        border.color: Theme.frostBorder

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 14
            spacing: 10

            // Header + Live Mood Dots
            RowLayout {
                Layout.fillWidth: true
                Text {
                    text: "ᚹ  VALKYRIE HUD"
                    color: Theme.glacier
                    font.family: Theme.fontSans
                    font.pixelSize: 12
                    font.bold: true
                }
                Item { Layout.fillWidth: true }
                RowLayout {
                    spacing: 6
                    Repeater {
                        model: [
                            { id: "ice",     col: "#88C0D0" },
                            { id: "amber",   col: "#EBCB8B" },
                            { id: "crimson", col: "#BF616A" }
                        ]
                        delegate: Rectangle {
                            required property var modelData
                            width: 11
                            height: 11
                            radius: 6
                            color: modelData.col
                            border.width: Theme.currentMood === modelData.id ? 2 : 0
                            border.color: Theme.glacier
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    Theme.setMood(modelData.id)
                                    moodProc.moodName = modelData.id
                                    moodProc.running = true
                                }
                            }
                        }
                    }
                }
            }

            // CPU Sparkline Card
            Rectangle {
                Layout.fillWidth: true
                height: 60
                radius: 10
                color: Theme.fjord
                border.width: 1
                border.color: Theme.frostBorder

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 4
                    RowLayout {
                        Layout.fillWidth: true
                        Text { text: "CPU"; color: Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 10 }
                        Item { Layout.fillWidth: true }
                        Text { text: hud.shellRoot.cpuPercent + "%"; color: Theme.glacier; font.family: Theme.fontMono; font.pixelSize: 11; font.bold: true }
                    }
                    Canvas {
                        id: cpuCanvas
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        property var pts: hud.shellRoot.cpuHistory
                        property color lineCol: Theme.ice
                        onPtsChanged: requestPaint()
                        onLineColChanged: requestPaint()
                        onPaint: {
                            var ctx = getContext("2d")
                            ctx.clearRect(0, 0, width, height)
                            if (!pts || pts.length < 2) return
                            ctx.strokeStyle = Theme.ice.toString()
                            ctx.lineWidth = 2
                            ctx.beginPath()
                            for (var i = 0; i < pts.length; i++) {
                                var x = (i / (pts.length - 1)) * width
                                var y = height - Math.min(1, pts[i] / 100) * (height - 4) - 2
                                if (i === 0) ctx.moveTo(x, y)
                                else ctx.lineTo(x, y)
                            }
                            ctx.stroke()
                        }
                    }
                }
            }

            // GPU Sparkline Card
            Rectangle {
                Layout.fillWidth: true
                height: 60
                radius: 10
                color: Theme.fjord
                border.width: 1
                border.color: Theme.frostBorder

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 4
                    RowLayout {
                        Layout.fillWidth: true
                        Text { text: "GPU TEMP"; color: Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 10 }
                        Item { Layout.fillWidth: true }
                        Text { text: hud.shellRoot.gpuTemp + "°C"; color: Theme.ice; font.family: Theme.fontMono; font.pixelSize: 11; font.bold: true }
                    }
                    Canvas {
                        id: gpuCanvas
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        property var pts: hud.shellRoot.gpuHistory
                        property color lineCol: Theme.aurora
                        onPtsChanged: requestPaint()
                        onLineColChanged: requestPaint()
                        onPaint: {
                            var ctx = getContext("2d")
                            ctx.clearRect(0, 0, width, height)
                            if (!pts || pts.length < 2) return
                            ctx.strokeStyle = Theme.aurora.toString()
                            ctx.lineWidth = 2
                            ctx.beginPath()
                            for (var i = 0; i < pts.length; i++) {
                                var x = (i / (pts.length - 1)) * width
                                var y = height - Math.min(1, pts[i] / 100) * (height - 4) - 2
                                if (i === 0) ctx.moveTo(x, y)
                                else ctx.lineTo(x, y)
                            }
                            ctx.stroke()
                        }
                    }
                }
            }

            // Memory Bar
            Rectangle {
                Layout.fillWidth: true
                height: 40
                radius: 10
                color: Theme.fjord
                border.width: 1
                border.color: Theme.frostBorder

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 5
                    RowLayout {
                        Layout.fillWidth: true
                        Text { text: "MEMORY"; color: Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 10 }
                        Item { Layout.fillWidth: true }
                        Text { text: hud.shellRoot.ramUsed + " / " + hud.shellRoot.ramTotal; color: Theme.glacier; font.family: Theme.fontMono; font.pixelSize: 10 }
                    }
                    Rectangle {
                        Layout.fillWidth: true
                        height: 5
                        radius: 3
                        color: "#332E3440"
                        Rectangle {
                            width: parent.width * Math.min(1, hud.shellRoot.ramRatio)
                            Behavior on width { NumberAnimation { duration: Theme.animSlow; easing.type: Easing.OutCubic } }
                            height: parent.height
                            radius: 3
                            color: Theme.ice
                        }
                    }
                }
            }

            // Wi-Fi & Bluetooth Quick Toggles
            RowLayout {
                Layout.fillWidth: true
                spacing: 8

                Rectangle {
                    Layout.fillWidth: true
                    height: 34
                    radius: 8
                    color: hud.shellRoot.wifiName !== "Offline" ? "#2688C0D0" : Theme.fjord
                    border.width: 1
                    border.color: hud.shellRoot.wifiName !== "Offline" ? Theme.ice : Theme.frostBorder
                    Text {
                        anchors.centerIn: parent
                        text: "  " + hud.shellRoot.wifiName
                        color: Theme.glacier
                        font.family: Theme.fontMono
                        font.pixelSize: 10
                        elide: Text.ElideRight
                        width: parent.width - 12
                        horizontalAlignment: Text.AlignHCenter
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: wifiToggleProc.running = true
                    }
                }

                Rectangle {
                    width: 84
                    height: 34
                    radius: 8
                    color: hud.shellRoot.btOn ? "#2688C0D0" : Theme.fjord
                    border.width: 1
                    border.color: hud.shellRoot.btOn ? Theme.ice : Theme.frostBorder
                    Text {
                        anchors.centerIn: parent
                        text: "  " + (hud.shellRoot.btOn ? "On" : "Off")
                        color: Theme.glacier
                        font.family: Theme.fontMono
                        font.pixelSize: 10
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: btToggleProc.running = true
                    }
                }
            }

            // Volume Slider + Sink Label
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Text {
                    text: hud.shellRoot.audioSink
                    color: Theme.slateText
                    font.family: Theme.fontMono
                    font.pixelSize: 9
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    Text { text: ""; color: Theme.slateText; font.family: Theme.fontMono; font.pixelSize: 12 }
                    Slider {
                        Layout.fillWidth: true
                        from: 0
                        to: 1
                        value: hud.volume
                        onMoved: {
                            hud.volume = value
                            volProc.running = true
                        }
                    }
                }
            }

            // Instant Replay Toggle Card
            Rectangle {
                Layout.fillWidth: true
                height: 36
                radius: 10
                color: hud.replayOn ? "#3388C0D0" : Theme.fjord
                border.width: 1
                border.color: hud.replayOn ? Theme.ice : Theme.frostBorder

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    Text {
                        text: "INSTANT REPLAY (60s)"
                        color: hud.replayOn ? Theme.ice : Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 10
                        font.bold: true
                    }
                    Item { Layout.fillWidth: true }
                    Text {
                        text: hud.replayOn ? "REC" : "OFF"
                        color: hud.replayOn ? Theme.crimson : Theme.slateText
                        font.family: Theme.fontMono
                        font.pixelSize: 10
                        font.bold: true
                    }
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        hud.replayOn = !hud.replayOn
                        replayToggleProc.running = true
                    }
                }
            }

            // Game Mode Switch Card
            Rectangle {
                Layout.fillWidth: true
                height: 36
                radius: 10
                color: hud.shellRoot.gameMode ? "#33EBCB8B" : Theme.fjord
                border.width: 1
                border.color: hud.shellRoot.gameMode ? Theme.amber : Theme.frostBorder

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    Text {
                        text: "GAME MODE"
                        color: hud.shellRoot.gameMode ? Theme.amber : Theme.glacier
                        font.family: Theme.fontSans
                        font.pixelSize: 11
                        font.bold: true
                    }
                    Item { Layout.fillWidth: true }
                    Rectangle {
                        width: 34
                        height: 18
                        radius: 9
                        color: hud.shellRoot.gameMode ? Theme.amber : "#552E3440"
                        Rectangle {
                            x: hud.shellRoot.gameMode ? 18 : 2
                            Behavior on x { NumberAnimation { duration: Theme.animFast; easing.type: Easing.OutCubic } }
                            y: 2
                            width: 14
                            height: 14
                            radius: 7
                            color: Theme.obsidianSolid
                        }
                    }
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: hud.shellRoot.toggleGameMode()
                }
            }
        }
    }
}
