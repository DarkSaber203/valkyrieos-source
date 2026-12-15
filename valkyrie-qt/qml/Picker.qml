import QtQuick
import QtQuick.Window
import org.kde.layershell as LayerShell
import Valkyrie

// Colour picker (Super+Shift+C): full-screen frozen screenshot with a circular 15x15 magnifier
// and live colour chip. Click/Enter/Space copies; Tab cycles Hex/RGB/HSL; Esc or right-click cancels.
Window {
    id: win
    color: "transparent"
    visible: true

    LayerShell.Window.scope: "valkyrie-picker"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                               | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

    Shell { id: look }
    PickerModel {
        id: picker
        onClosingChanged: if (closing) win.cancel()
        onGridChanged: magnifier.requestPaint()
    }

    function tr(text) { return look.tr(text) }

    property real pointerX: width / 2
    property real pointerY: height / 2
    readonly property int magSize: 150
    readonly property real magX: (pointerX + 30 + magSize > width) ? (pointerX - 30 - magSize) : (pointerX + 30)
    readonly property real magY: (pointerY + 30 + magSize + 40 > height) ? (pointerY - 30 - magSize - 40) : (pointerY + 30)

    function accept() {
        picker.pick()
        Qt.quit()
    }

    function cancel() {
        picker.cleanup()
        Qt.quit()
    }

    Shortcut { sequence: "Escape"; onActivated: win.cancel() }
    Shortcut { sequence: "Tab"; onActivated: picker.cycleFormat() }
    Shortcut { sequence: "Backtab"; onActivated: picker.cycleFormat() }
    Shortcut { sequence: "Return"; onActivated: win.accept() }
    Shortcut { sequence: "Enter"; onActivated: win.accept() }
    Shortcut { sequence: "Space"; onActivated: win.accept() }

    // Frozen screen capture
    Image {
        anchors.fill: parent
        source: Qt.url(picker.source)
        fillMode: Image.Stretch
        smooth: false
    }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: Qt.CrossCursor
        onPositionChanged: (mouse) => {
            win.pointerX = mouse.x
            win.pointerY = mouse.y
            picker.hover(mouse.x, mouse.y, win.width, win.height)
        }
        onClicked: (mouse) => {
            if (mouse.button === Qt.RightButton)
                win.cancel()
            else
                win.accept()
        }
    }

    // Top hint pill
    Rectangle {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: parent.top
        anchors.topMargin: 24
        width: hintText.implicitWidth + 28
        height: 34
        radius: 17
        color: look.alpha(look.bg, 0.90)
        border.width: 1
        border.color: look.alpha(look.accent, 0.35)

        Text {
            id: hintText
            anchors.centerIn: parent
            text: win.tr("Click to copy the colour · Tab changes the format · Esc cancels")
            color: look.text
            font.family: "Inter"
            font.pixelSize: Math.round(13 * look.textScale)
        }
    }

    // Circular magnifier + colour chip
    Item {
        visible: picker.hasColour
        x: win.magX
        y: win.magY
        width: win.magSize
        height: win.magSize + 40

        Canvas {
            id: magnifier
            width: win.magSize
            height: win.magSize
            onPaint: {
                const ctx = getContext("2d")
                ctx.clearRect(0, 0, width, height)
                const cells = JSON.parse(picker.grid || "[]")
                if (cells.length !== 225) return
                const cell = 10
                const half = width / 2
                ctx.save()
                ctx.beginPath()
                ctx.arc(half, half, half - 1.5, 0, Math.PI * 2)
                ctx.clip()
                for (let row = 0; row < 15; row++) {
                    for (let col = 0; col < 15; col++) {
                        ctx.fillStyle = cells[row * 15 + col]
                        ctx.fillRect(col * cell, row * cell, cell, cell)
                    }
                }
                ctx.restore()
                // Highlight the center pixel
                ctx.strokeStyle = "#0D0F17"
                ctx.lineWidth = 3
                ctx.strokeRect(7 * cell, 7 * cell, cell, cell)
                ctx.strokeStyle = "#FFFFFF"
                ctx.lineWidth = 1.5
                ctx.strokeRect(7 * cell + 1, 7 * cell + 1, cell - 2, cell - 2)
                // Outer rim
                ctx.beginPath()
                ctx.arc(half, half, half - 1.5, 0, Math.PI * 2)
                ctx.strokeStyle = "#0D0F17"
                ctx.lineWidth = 3
                ctx.stroke()
            }
        }

        Rectangle {
            anchors.horizontalCenter: parent.horizontalCenter
            y: win.magSize + 10
            width: chipText.implicitWidth + 24
            height: 28
            radius: 6
            color: picker.chipColour || "#000000"
            border.width: 2
            border.color: "#0D0F17"

            Text {
                id: chipText
                anchors.centerIn: parent
                text: picker.colourText
                color: picker.darkInk ? "#0D0F17" : "#F7F9FC"
                font.family: "monospace"
                font.pixelSize: 13
                font.weight: Font.Bold
            }
        }
    }
}
