import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.impl
import org.kde.layershell as LayerShell
import Valkyrie

// The volume, brightness and workspace pop-up, above the taskbar. It closes 1.8 s after the
// last change; the bar slides to each new level.
Window {
    id: win
    color: "transparent"
    width: box.width
    height: box.height
    visible: true

    LayerShell.Window.scope: "valkyrie-osd"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorBottom
    LayerShell.Window.margins.bottom: 16
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    Shell { id: look }
    OsdModel {
        id: osd
        onChangesChanged: hide.restart()
    }
    // Counted from the first change shown, so a slow start does not cut the pop-up short.
    Timer { id: hide; interval: 1800; running: true; onTriggered: Qt.quit() }

    Rectangle {
        id: box
        width: row.implicitWidth + 36
        height: row.implicitHeight + 24
        radius: 16
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.55)

        RowLayout {
            id: row
            anchors.centerIn: parent
            spacing: 12
            IconImage {
                name: osd.icon
                Layout.preferredWidth: 20
                Layout.preferredHeight: 20
                sourceSize: Qt.size(20, 20)
                color: look.text
            }
            Rectangle {
                Layout.preferredWidth: 170
                Layout.preferredHeight: 6
                radius: 3
                color: look.border
                Rectangle {
                    height: parent.height
                    radius: 3
                    color: look.accent
                    width: parent.width * osd.fraction
                    Behavior on width { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                }
            }
            Text {
                text: osd.label
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                horizontalAlignment: Text.AlignRight
                Layout.preferredWidth: 40
            }
        }
    }
}
