// The wallpaper, blurred. Main.qml loads this through a Loader, so if this Qt has no
// QtQuick.Effects (it needs Qt 6.5) the login screen simply shows the wallpaper sharp.
import QtQuick
import QtQuick.Effects

Item {
    id: blur
    property url picture

    Image {
        id: wall
        anchors.fill: parent
        source: blur.picture
        fillMode: Image.PreserveAspectCrop
        visible: false
    }

    MultiEffect {
        anchors.fill: parent
        source: wall
        blurEnabled: true
        blur: 1.0
        blurMax: 48
        saturation: -0.1
    }
}
