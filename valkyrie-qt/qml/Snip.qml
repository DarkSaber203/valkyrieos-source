import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Picture / screenshot editor: Pen (P), Highlighter (H), Arrow (A), Box (R), Text (T),
// Hide/pixelate (X), Crop (C), Undo (Ctrl+Z), Redo (Ctrl+Shift+Z/Ctrl+Y), Copy (Ctrl+C), Save (Ctrl+S).
Window {
    id: win

    readonly property bool maximized: visibility === Window.Maximized

    title: "Ullr — " + tr("Picture Editor")
    width: 1060
    height: 700
    minimumWidth: 860
    minimumHeight: 480
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    SnipModel {
        id: snip
        onPaintSeqChanged: viewCanvas.requestPaint()
    }

    property bool forceClose: false
    property int imgW: 1
    property int imgH: 1
    property bool imgReady: false
    property bool baseReady: false
    property string pendingExportMode: ""
    property string pendingExportPath: ""
    property real pendingTextX: 0
    property real pendingTextY: 0

    readonly property var marks: JSON.parse(snip.marksJson || "[]")
    readonly property var crop: JSON.parse(snip.cropJson || '{"x":0,"y":0,"w":1,"h":1,"active":false}')
    readonly property var swatches: JSON.parse(snip.coloursJson || "[]")

    function tr(t) { return look.tr(t) }

    function fitFor(areaW, areaH) {
        const iw = Math.max(1, win.imgW)
        const ih = Math.max(1, win.imgH)
        const scale = Math.max(0.01, Math.min(1.0, Math.min(areaW / iw, areaH / ih)))
        return {
            scale: scale,
            x: Math.floor((areaW - iw * scale) / 2),
            y: Math.floor((areaH - ih * scale) / 2)
        }
    }

    function paintPixelated(ctx, rx, ry, rw, rh, block) {
        if (!win.baseReady || rw < 1 || rh < 1) return
        const x0 = Math.max(0, Math.floor(rx))
        const y0 = Math.max(0, Math.floor(ry))
        const x1 = Math.min(win.imgW, Math.ceil(rx + rw))
        const y1 = Math.min(win.imgH, Math.ceil(ry + rh))
        if (x1 <= x0 || y1 <= y0) return
        const baseCtx = baseCanvas.getContext("2d")
        const imgData = baseCtx.getImageData(x0, y0, x1 - x0, y1 - y0)
        const d = imgData.data
        const w = x1 - x0
        const h = y1 - y0
        const step = Math.max(2, Math.round(block))
        for (let by = 0; by < h; by += step) {
            const bh = Math.min(step, h - by)
            for (let bx = 0; bx < w; bx += step) {
                const bw = Math.min(step, w - bx)
                let sr = 0, sg = 0, sb = 0, n = 0
                for (let py = by; py < by + bh; py++) {
                    for (let px = bx; px < bx + bw; px++) {
                        const idx = (py * w + px) * 4
                        sr += d[idx]
                        sg += d[idx + 1]
                        sb += d[idx + 2]
                        n++
                    }
                }
                if (n > 0) {
                    ctx.fillStyle = "rgb(" + Math.round(sr / n) + "," + Math.round(sg / n) + "," + Math.round(sb / n) + ")"
                    ctx.fillRect(x0 + bx, y0 + by, bw, bh)
                }
            }
        }
    }

    function paintMarks(ctx, markList) {
        const block = Math.max(6.0, Math.max(win.imgW, win.imgH) / 100.0)
        for (let i = 0; i < markList.length; i++) {
            const m = markList[i]
            ctx.save()
            ctx.lineCap = "round"
            ctx.lineJoin = "round"
            if (m.kind === "pen" || m.kind === "highlight") {
                const pts = m.points || []
                if (pts.length > 0) {
                    ctx.strokeStyle = m.colour
                    if (m.kind === "highlight") {
                        ctx.globalAlpha = 0.4
                        ctx.lineWidth = m.width * 4.0
                        ctx.lineCap = "butt"
                    } else {
                        ctx.lineWidth = m.width
                    }
                    ctx.beginPath()
                    ctx.moveTo(pts[0][0], pts[0][1])
                    if (pts.length === 1) {
                        ctx.lineTo(pts[0][0] + 0.1, pts[0][1])
                    } else {
                        for (let j = 1; j < pts.length; j++)
                            ctx.lineTo(pts[j][0], pts[j][1])
                    }
                    ctx.stroke()
                }
            } else if (m.kind === "arrow") {
                ctx.strokeStyle = m.colour
                ctx.lineWidth = m.width
                ctx.beginPath()
                ctx.moveTo(m.from[0], m.from[1])
                ctx.lineTo(m.to[0], m.to[1])
                ctx.stroke()
                ctx.beginPath()
                ctx.moveTo(m.barb_a[0], m.barb_a[1])
                ctx.lineTo(m.to[0], m.to[1])
                ctx.lineTo(m.barb_b[0], m.barb_b[1])
                ctx.stroke()
            } else if (m.kind === "box") {
                ctx.strokeStyle = m.colour
                ctx.lineWidth = m.width
                ctx.strokeRect(m.x, m.y, m.w, m.h)
            } else if (m.kind === "text") {
                const size = m.width
                ctx.font = "bold " + Math.round(size) + "px Inter, sans-serif"
                const lines = (m.text || "").split("\n")
                for (let li = 0; li < lines.length; li++) {
                    const ty = m.y + size * (1.0 + 1.2 * li)
                    ctx.strokeStyle = m.outline
                    ctx.lineWidth = Math.max(2, size / 5.0)
                    ctx.strokeText(lines[li], m.x, ty)
                    ctx.fillStyle = m.colour
                    ctx.fillText(lines[li], m.x, ty)
                }
            } else if (m.kind === "hide") {
                win.paintPixelated(ctx, m.x, m.y, m.w, m.h, block)
            }
            ctx.restore()
        }
    }

    function startExport(mode) {
        if (!win.imgReady) return
        if (mode === "save" && !snip.hasEdits()) {
            snip.confirmSaved()
            return
        }
        const path = mode === "copy" ? snip.tempCopyPath() : snip.nextSavePath()
        win.pendingExportMode = mode
        win.pendingExportPath = path
        exportCanvas.requestPaint()
    }

    function deleteAndClose() {
        if (!snip.hasSource) return
        if (snip.deleteSource()) {
            win.forceClose = true
            win.close()
        }
    }

    onClosing: (close) => {
        if (snip.dirty && !win.forceClose) {
            close.accepted = false
            closeDialog.open()
        }
    }

    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }

    // Offscreen backing canvases (kept visible behind the opaque frame so Qt always renders them).
    Item {
        x: 0; y: 0; width: 1; height: 1; z: -10; clip: true
        Canvas {
            id: baseCanvas
            width: win.imgW
            height: win.imgH
            canvasSize: Qt.size(win.imgW, win.imgH)
            renderTarget: Canvas.Image
            renderStrategy: Canvas.Immediate
            onPaint: {
                if (!win.imgReady || displayImg.status !== Image.Ready) return
                const ctx = getContext("2d")
                ctx.reset()
                ctx.clearRect(0, 0, win.imgW, win.imgH)
                ctx.drawImage(displayImg, 0, 0, win.imgW, win.imgH)
                win.baseReady = true
                viewCanvas.requestPaint()
            }
        }
        Canvas {
            id: exportCanvas
            width: Math.max(1, win.crop.w || win.imgW)
            height: Math.max(1, win.crop.h || win.imgH)
            canvasSize: Qt.size(Math.max(1, win.crop.w || win.imgW), Math.max(1, win.crop.h || win.imgH))
            renderTarget: Canvas.Image
            renderStrategy: Canvas.Immediate
            onPaint: {
                if (win.pendingExportMode === "" || !win.imgReady || displayImg.status !== Image.Ready) return
                const mode = win.pendingExportMode
                const target = win.pendingExportPath
                win.pendingExportMode = ""
                const c = win.crop
                const cw = Math.max(1, c.w || win.imgW)
                const ch = Math.max(1, c.h || win.imgH)
                const ctx = getContext("2d")
                ctx.reset()
                ctx.clearRect(0, 0, cw, ch)
                ctx.save()
                ctx.translate(-(c.x || 0), -(c.y || 0))
                ctx.drawImage(displayImg, 0, 0, win.imgW, win.imgH)
                win.paintMarks(ctx, win.marks)
                ctx.restore()
                const ok = exportCanvas.save(target)
                if (mode === "copy")
                    snip.finishCopy(target, ok)
                else
                    snip.finishSave(target, ok)
            }
        }
    }

    // Keyboard shortcuts
    Shortcut { sequence: "Ctrl+Z"; onActivated: snip.undo() }
    Shortcut { sequence: "Ctrl+Shift+Z"; onActivated: snip.redo() }
    Shortcut { sequence: "Ctrl+Y"; onActivated: snip.redo() }
    Shortcut { sequence: "Ctrl+C"; enabled: !textPopup.opened; onActivated: win.startExport("copy") }
    Shortcut { sequence: "Ctrl+S"; onActivated: win.startExport("save") }
    Shortcut { sequence: "Delete"; enabled: !textPopup.opened && !closeDialog.opened && snip.hasSource; onActivated: win.deleteAndClose() }
    Shortcut { sequence: "Escape"; enabled: !textPopup.opened && !closeDialog.opened; onActivated: win.close() }
    Shortcut { sequence: "P"; enabled: !textPopup.opened; onActivated: snip.chooseTool("pen") }
    Shortcut { sequence: "H"; enabled: !textPopup.opened; onActivated: snip.chooseTool("highlighter") }
    Shortcut { sequence: "A"; enabled: !textPopup.opened; onActivated: snip.chooseTool("arrow") }
    Shortcut { sequence: "R"; enabled: !textPopup.opened; onActivated: snip.chooseTool("box") }
    Shortcut { sequence: "T"; enabled: !textPopup.opened; onActivated: snip.chooseTool("text") }
    Shortcut { sequence: "X"; enabled: !textPopup.opened; onActivated: snip.chooseTool("hide") }
    Shortcut { sequence: "C"; enabled: !textPopup.opened; onActivated: snip.chooseTool("crop") }

    Rectangle {
        anchors.fill: parent
        radius: win.maximized ? 0 : 18
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: win.maximized ? 0 : (look.contrast ? 2 : 1)
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
        clip: true

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 1
            spacing: 0

            WindowBar {
                Layout.fillWidth: true
                shell: look
                window: win
                title: "Ullr — " + win.tr("Picture Editor")
                iconName: "applications-graphics-symbolic"
            }

            // ---- Toolbar: tools, swatches, thickness, undo/redo, copy/save
            Rectangle {
                Layout.fillWidth: true
                Layout.leftMargin: 14
                Layout.rightMargin: 14
                Layout.bottomMargin: 8
                Layout.preferredHeight: 48
                radius: 12
                color: look.alpha(look.panel, 0.9)
                border.width: 1
                border.color: look.border

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 6

                    // Tool buttons
                    Repeater {
                        model: [
                            { id: "pen", label: "Pen", key: "P" },
                            { id: "highlighter", label: "Highlighter", key: "H" },
                            { id: "arrow", label: "Arrow", key: "A" },
                            { id: "box", label: "Box", key: "R" },
                            { id: "text", label: "Text", key: "T" },
                            { id: "hide", label: "Hide", key: "X" },
                            { id: "crop", label: "Crop", key: "C" }
                        ]
                        delegate: Rectangle {
                            id: tBtn
                            required property var modelData
                            readonly property bool active: snip.tool === modelData.id
                            Layout.preferredHeight: 32
                            Layout.preferredWidth: tLbl.implicitWidth + 18
                            radius: 8
                            color: active ? look.alpha(look.accent, 0.28)
                                : tArea.containsMouse ? look.alpha(look.raised, 0.85) : "transparent"
                            border.width: active ? 1 : 0
                            border.color: look.alpha(look.accent, 0.6)
                            Text {
                                id: tLbl
                                anchors.centerIn: parent
                                text: win.tr(tBtn.modelData.label)
                                color: tBtn.active ? look.accent : look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                                font.weight: tBtn.active ? Font.DemiBold : Font.Normal
                            }
                            MouseArea {
                                id: tArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: snip.chooseTool(tBtn.modelData.id)
                            }
                            ToolTip.visible: tArea.containsMouse
                            ToolTip.delay: 500
                            ToolTip.text: win.tr(tBtn.modelData.label) + " (" + tBtn.modelData.key + ")"
                        }
                    }

                    Rectangle { Layout.preferredWidth: 1; Layout.preferredHeight: 22; color: look.border }

                    // Colour swatches
                    Row {
                        spacing: 4
                        Repeater {
                            model: win.swatches
                            delegate: Rectangle {
                                id: sw
                                required property string modelData
                                required property int index
                                readonly property bool selected: snip.colourIndex === index
                                width: 22; height: 22; radius: 11
                                color: selected ? look.alpha(look.accent, 0.32) : "transparent"
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: 16; height: 16; radius: 8
                                    color: sw.modelData
                                    border.width: 1
                                    border.color: "#888888"
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: snip.chooseColour(sw.index)
                                }
                            }
                        }
                    }

                    // Line width slider (1..10)
                    Slider {
                        id: widthSlider
                        Layout.preferredWidth: 84
                        from: 1
                        to: 10
                        stepSize: 1
                        value: snip.step
                        onMoved: snip.chooseStep(value)
                    }

                    Item { Layout.fillWidth: true }

                    // Undo / Redo
                    Rectangle {
                        Layout.preferredWidth: 32; Layout.preferredHeight: 32; radius: 8
                        opacity: snip.canUndo ? 1.0 : 0.4
                        color: undoArea.containsMouse && snip.canUndo ? look.alpha(look.raised, 0.85) : "transparent"
                        IconImage { anchors.centerIn: parent; name: "edit-undo-symbolic"; width: 16; height: 16; sourceSize: Qt.size(16, 16); color: look.text }
                        MouseArea { id: undoArea; anchors.fill: parent; hoverEnabled: true; enabled: snip.canUndo; cursorShape: Qt.PointingHandCursor; onClicked: snip.undo() }
                        ToolTip.visible: undoArea.containsMouse; ToolTip.text: win.tr("Undo") + " (Ctrl+Z)"; ToolTip.delay: 500
                    }
                    Rectangle {
                        Layout.preferredWidth: 32; Layout.preferredHeight: 32; radius: 8
                        opacity: snip.canRedo ? 1.0 : 0.4
                        color: redoArea.containsMouse && snip.canRedo ? look.alpha(look.raised, 0.85) : "transparent"
                        IconImage { anchors.centerIn: parent; name: "edit-redo-symbolic"; width: 16; height: 16; sourceSize: Qt.size(16, 16); color: look.text }
                        MouseArea { id: redoArea; anchors.fill: parent; hoverEnabled: true; enabled: snip.canRedo; cursorShape: Qt.PointingHandCursor; onClicked: snip.redo() }
                        ToolTip.visible: redoArea.containsMouse; ToolTip.text: win.tr("Redo") + " (Ctrl+Shift+Z)"; ToolTip.delay: 500
                    }

                    StoreButton {
                        shell: look
                        danger: true
                        text: win.tr("Delete")
                        enabled: snip.hasSource
                        onClicked: win.deleteAndClose()
                    }
                    StoreButton {
                        shell: look
                        text: win.tr("Copy")
                        enabled: win.imgReady
                        onClicked: win.startExport("copy")
                    }
                    StoreButton {
                        shell: look
                        primary: true
                        text: win.tr("Save")
                        enabled: win.imgReady
                        onClicked: win.startExport("save")
                    }
                }
            }

            // ---- Picture canvas
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.leftMargin: 14
                Layout.rightMargin: 14
                radius: 12
                color: "#111318"
                border.width: 1
                border.color: look.border
                clip: true

                Item {
                    id: stage
                    anchors.fill: parent
                    anchors.margins: 6
                    readonly property var fit: win.fitFor(width, height)

                    Image {
                        id: displayImg
                        x: stage.fit.x
                        y: stage.fit.y
                        width: Math.max(1, Math.round(win.imgW * stage.fit.scale))
                        height: Math.max(1, Math.round(win.imgH * stage.fit.scale))
                        smooth: true
                        mipmap: true
                        source: snip.imageUrl ? Qt.url(snip.imageUrl) : ""
                        onStatusChanged: {
                            if (status === Image.Ready && implicitWidth > 0 && implicitHeight > 0) {
                                win.imgW = implicitWidth
                                win.imgH = implicitHeight
                                win.imgReady = true
                                snip.setImageSize(implicitWidth, implicitHeight)
                                win.width = Math.max(900, Math.min(1280, implicitWidth + 60))
                                win.height = Math.max(560, Math.min(860, implicitHeight + 190))
                                baseCanvas.requestPaint()
                                viewCanvas.requestPaint()
                            }
                        }
                    }

                    Canvas {
                        id: viewCanvas
                        anchors.fill: parent
                        renderTarget: Canvas.Image
                        onWidthChanged: requestPaint()
                        onHeightChanged: requestPaint()
                        onPaint: {
                            const ctx = getContext("2d")
                            ctx.reset()
                            ctx.clearRect(0, 0, width, height)
                            if (!win.imgReady) return

                            const fit = stage.fit
                            ctx.save()
                            ctx.translate(fit.x, fit.y)
                            ctx.scale(fit.scale, fit.scale)
                            win.paintMarks(ctx, win.marks)

                            const c = win.crop
                            if (c && c.active) {
                                // Darken outside the crop rectangle.
                                ctx.fillStyle = "rgba(0, 0, 0, 0.55)"
                                ctx.fillRect(0, 0, win.imgW, c.y)
                                ctx.fillRect(0, c.y + c.h, win.imgW, win.imgH - (c.y + c.h))
                                ctx.fillRect(0, c.y, c.x, c.h)
                                ctx.fillRect(c.x + c.w, c.y, win.imgW - (c.x + c.w), c.h)

                                ctx.strokeStyle = "#FFFFFF"
                                ctx.lineWidth = 1.5 / fit.scale
                                ctx.strokeRect(c.x, c.y, c.w, c.h)
                            }
                            ctx.restore()
                        }

                        MouseArea {
                            anchors.fill: parent
                            enabled: win.imgReady
                            cursorShape: Qt.CrossCursor
                            onPressed: (mouse) => {
                                const fit = stage.fit
                                const ix = (mouse.x - fit.x) / fit.scale
                                const iy = (mouse.y - fit.y) / fit.scale
                                if (snip.tool === "text") {
                                    win.pendingTextX = ix
                                    win.pendingTextY = iy
                                    textInput.text = ""
                                    textPopup.open()
                                    textInput.forceActiveFocus()
                                    return
                                }
                                snip.beginMark(ix, iy)
                            }
                            onPositionChanged: (mouse) => {
                                if (!(mouse.buttons & Qt.LeftButton) || snip.tool === "text") return
                                const fit = stage.fit
                                snip.updateMark((mouse.x - fit.x) / fit.scale, (mouse.y - fit.y) / fit.scale)
                            }
                            onReleased: {
                                if (snip.tool !== "text")
                                    snip.finishMark()
                            }
                        }
                    }
                }

                Text {
                    anchors.centerIn: parent
                    visible: !snip.hasSource
                    text: snip.statusText
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(14 * look.textScale)
                }
            }

            // ---- Status bar
            Text {
                Layout.fillWidth: true
                Layout.leftMargin: 18
                Layout.rightMargin: 18
                Layout.topMargin: 6
                Layout.bottomMargin: 10
                text: snip.hasSource ? (snip.statusText || " ") : " "
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                elide: Text.ElideMiddle
            }
        }
    }

    // ---- Text annotation popup
    Popup {
        id: textPopup
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: 340
        modal: true
        focus: true
        padding: 16
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

        Overlay.modal: Rectangle { color: "#44000000" }
        background: Rectangle {
            radius: 14
            color: look.panel
            border.width: 1
            border.color: look.alpha(look.accent, 0.4)
        }
        contentItem: ColumnLayout {
            spacing: 10
            TextField {
                id: textInput
                Layout.fillWidth: true
                placeholderText: win.tr("Type, then press Enter")
                placeholderTextColor: look.dim
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                leftPadding: 10; rightPadding: 10; topPadding: 8; bottomPadding: 8
                background: Rectangle {
                    radius: 10
                    color: look.bg
                    border.width: 1
                    border.color: textInput.activeFocus ? look.accent : look.border
                }
                onAccepted: {
                    snip.addText(win.pendingTextX, win.pendingTextY, text)
                    textPopup.close()
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 8
                StoreButton { shell: look; text: win.tr("Cancel"); onClicked: textPopup.close() }
                StoreButton {
                    shell: look
                    primary: true
                    text: win.tr("Add")
                    onClicked: {
                        snip.addText(win.pendingTextX, win.pendingTextY, textInput.text)
                        textPopup.close()
                    }
                }
            }
        }
    }

    // ---- Unsaved changes close prompt
    StoreDialog {
        id: closeDialog
        shell: look
        danger: true
        title: win.tr("Close without saving?")
        text: win.tr("The changes you made to this picture will be lost.")
        accept: win.tr("Close without saving")
        onAccepted: {
            win.forceClose = true
            win.close()
        }
    }

    ResizeHandles { window: win }
}
