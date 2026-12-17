import QtQuick
import QtQuick.Window
import QtQml.Models
import QtMultimedia
import org.kde.layershell as LayerShell

// A separate process from the dock. Each display gets a background surface.
// No AudioOutput is attached. Wallpaper sound must not interrupt other apps.
QtObject {
    id: root
    readonly property string fit: Application.arguments[2] || "fill"
    readonly property string movie: Application.arguments[3] || ""
    property Instantiator surfaces: Instantiator {
        model: Application.screens
        delegate: Window {
            id: window
            required property var modelData
            screen: modelData
            color: "black"
            visible: player.hasVideo
            flags: Qt.FramelessWindowHint | Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
            LayerShell.Window.screenConfiguration: LayerShell.Window.ScreenFromQWindow
            LayerShell.Window.scope: "wallpaper"
            LayerShell.Window.layer: LayerShell.Window.LayerBackground
            LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                                       | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
            LayerShell.Window.exclusionZone: -1
            LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

            VideoOutput {
                id: output
                anchors.fill: parent
                fillMode: root.fit === "fit" ? VideoOutput.PreserveAspectFit
                          : root.fit === "stretch" ? VideoOutput.Stretch : VideoOutput.PreserveAspectCrop
            }
            MediaPlayer {
                id: player
                videoOutput: output
                loops: MediaPlayer.Infinite
                onErrorOccurred: (error, message) => {
                    console.warn("Wallpaper playback failed", message)
                    Qt.exit(1)
                }
                Component.onCompleted: {
                    source = root.movie
                    play()
                }
            }
            Timer {
                // Some invalid files open as audio only without reporting an error.
                interval: 15000
                running: !player.hasVideo
                onTriggered: Qt.exit(1)
            }
        }
    }
}
