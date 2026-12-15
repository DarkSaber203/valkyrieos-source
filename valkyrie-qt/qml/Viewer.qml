import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// Picture viewer: open one picture and the others in its folder are a key press away.
// Left/Right: previous/next. +/- or Ctrl+wheel: zoom. 0: fit. R/Shift+R: turn.
// E: picture editor. Delete: Trash. Escape: close.
Window {
    id: win

    readonly property bool maximized: visibility === Window.Maximized
    readonly property bool loadFailed: viewer.hasImage && pic.status === Image.Error
    readonly property string shownTitle: loadFailed
        ? (viewer.name + " (" + tr("cannot be opened") + ")")
        : (viewer.name || tr("Pictures"))

    title: shownTitle
    width: 960
    height: 680
    minimumWidth: 420
    minimumHeight: 340
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    ViewerModel {
        id: viewer
        onClosingChanged: if (closing) win.close()
        onSourceChanged: {
            scroll.contentX = 0
            scroll.contentY = 0
        }
    }

    function tr(text) { return look.tr(text) }

    readonly property bool sideways: (viewer.angle % 180) !== 0
    readonly property real naturalW: Math.max(1, pic.implicitWidth)
    readonly property real naturalH: Math.max(1, pic.implicitHeight)
    readonly property real effW: sideways ? naturalH : naturalW
    readonly property real effH: sideways ? naturalW : naturalH
    readonly property real fittedScale: (pic.status === Image.Ready && scroll.width > 0 && scroll.height > 0)
        ? Math.min(Math.max(1, scroll.width - 16) / effW, Math.max(1, scroll.height - 16) / effH)
        : 1.0
    readonly property real activeScale: viewer.zoom === 0 ? fittedScale : viewer.zoom
    readonly property int drawW: Math.max(1, Math.round(naturalW * activeScale))
    readonly property int drawH: Math.max(1, Math.round(naturalH * activeScale))
    readonly property int boxW: sideways ? drawH : drawW
    readonly property int boxH: sideways ? drawW : drawH

    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }

    component ToolBtn: Rectangle {
        id: btn
        property string iconName: ""
        property string tip: ""
        property bool danger: false
        signal clicked()

        implicitWidth: 34
        implicitHeight: 34
        radius: 10
        color: !btnArea.containsMouse ? "transparent"
            : danger ? "#BF616A" : look.alpha(look.accent, 0.18)
        scale: btnArea.pressed ? 0.94 : 1
        Behavior on scale { NumberAnimation { duration: 100 } }

        IconImage {
            anchors.centerIn: parent
            name: btn.iconName
            width: 18; height: 18
            sourceSize: Qt.size(18, 18)
            color: btnArea.containsMouse && btn.danger ? "#ECEFF4" : look.text
        }
        MouseArea {
            id: btnArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: btn.clicked()
        }
        ToolTip.visible: btn.tip !== "" && btnArea.containsMouse
        ToolTip.text: btn.tip
        ToolTip.delay: 500
        Accessible.role: Accessible.Button
        Accessible.name: btn.tip
    }

    Rectangle {
        id: frame
        anchors.fill: parent
        radius: win.maximized ? 0 : 18
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: win.maximized ? 0 : (look.contrast ? 2 : 1)
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
        clip: true

        Item {
            id: keys
            anchors.fill: parent
            focus: true
            Keys.onPressed: (event) => {
                const shift = (event.modifiers & Qt.ShiftModifier) !== 0
                if (event.key === Qt.Key_Left || event.key === Qt.Key_PageUp) {
                    viewer.step(-1)
                    event.accepted = true
                } else if (event.key === Qt.Key_Right || event.key === Qt.Key_PageDown || event.key === Qt.Key_Space) {
                    viewer.step(1)
                    event.accepted = true
                } else if (event.key === Qt.Key_Plus || event.key === Qt.Key_Equal) {
                    viewer.zoomBy(true, win.fittedScale)
                    event.accepted = true
                } else if (event.key === Qt.Key_Minus) {
                    viewer.zoomBy(false, win.fittedScale)
                    event.accepted = true
                } else if (event.key === Qt.Key_0) {
                    viewer.fit()
                    event.accepted = true
                } else if (event.key === Qt.Key_R) {
                    viewer.rotate(shift ? -90 : 90)
                    event.accepted = true
                } else if (event.key === Qt.Key_E) {
                    viewer.edit()
                    event.accepted = true
                } else if (event.key === Qt.Key_Delete) {
                    viewer.trash()
                    event.accepted = true
                } else if (event.key === Qt.Key_Escape) {
                    win.close()
                    event.accepted = true
                }
            }
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 1
            spacing: 0

            WindowBar {
                Layout.fillWidth: true
                shell: look
                window: win
                title: win.shownTitle
                iconName: "org.valkyrieos.Viewer"

                Text {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    visible: viewer.count !== ""
                    text: viewer.count
                    color: look.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * look.textScale)
                }
            }

            // Image viewport with pan/scroll and Ctrl+Wheel zoom.
            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true

                Flickable {
                    id: scroll
                    anchors.fill: parent
                    clip: true
                    contentWidth: Math.max(width, win.boxW + 16)
                    contentHeight: Math.max(height, win.boxH + 16)
                    interactive: viewer.zoom > 0 && (win.boxW + 16 > width || win.boxH + 16 > height)
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                    ScrollBar.horizontal: ScrollBar { policy: ScrollBar.AsNeeded }

                    Item {
                        width: scroll.contentWidth
                        height: scroll.contentHeight

                        Image {
                            id: pic
                            anchors.centerIn: parent
                            width: win.drawW
                            height: win.drawH
                            rotation: viewer.angle
                            visible: viewer.hasImage && status === Image.Ready
                            source: Qt.url(viewer.source)
                            fillMode: Image.Stretch
                            asynchronous: true
                            autoTransform: true
                            smooth: true
                            mipmap: true
                        }
                    }
                }

                // Empty or unreadable state
                Column {
                    anchors.centerIn: parent
                    spacing: 10
                    visible: !viewer.hasImage || win.loadFailed
                    IconImage {
                        anchors.horizontalCenter: parent.horizontalCenter
                        name: "image-missing"
                        width: 64; height: 64
                        sourceSize: Qt.size(64, 64)
                    }
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: win.shownTitle
                        color: look.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * look.textScale)
                    }
                }

                // Ctrl + scroll wheel zooms in/out.
                WheelHandler {
                    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                    acceptedModifiers: Qt.ControlModifier
                    onWheel: (event) => {
                        if (event.angleDelta.y !== 0) {
                            viewer.zoomBy(event.angleDelta.y > 0, win.fittedScale)
                            event.accepted = true
                        }
                    }
                }
            }

            // Bottom toolbar
            Row {
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 6
                Layout.bottomMargin: 10
                spacing: 6

                ToolBtn { iconName: "go-previous-symbolic"; tip: win.tr("Previous"); onClicked: viewer.step(-1) }
                ToolBtn { iconName: "go-next-symbolic"; tip: win.tr("Next"); onClicked: viewer.step(1) }
                ToolBtn { iconName: "zoom-out-symbolic"; tip: win.tr("Zoom out"); onClicked: viewer.zoomBy(false, win.fittedScale) }
                ToolBtn { iconName: "zoom-fit-best-symbolic"; tip: win.tr("Fit to window"); onClicked: viewer.fit() }
                ToolBtn { iconName: "zoom-in-symbolic"; tip: win.tr("Zoom in"); onClicked: viewer.zoomBy(true, win.fittedScale) }
                ToolBtn { iconName: "object-rotate-left-symbolic"; tip: win.tr("Turn left"); onClicked: viewer.rotate(-90) }
                ToolBtn { iconName: "object-rotate-right-symbolic"; tip: win.tr("Turn right"); onClicked: viewer.rotate(90) }
                ToolBtn { iconName: "document-edit-symbolic"; tip: win.tr("Edit"); onClicked: viewer.edit() }
                ToolBtn { iconName: "user-trash-symbolic"; tip: win.tr("Move to trash"); danger: true; onClicked: viewer.trash() }
            }
        }
    }

    ResizeHandles { window: win }
}
