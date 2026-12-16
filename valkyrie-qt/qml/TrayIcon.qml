import QtQuick
import QtQuick.Window
import QtQuick.Controls.impl

// One tray icon: a name from the icon theme, or a file (`source`). Programs may send a name the
// theme does not have; then `fallback` (the pixels they sent) or a plain program icon shows.
// Only symbolic icons take the text colour: anything else would turn into a flat blob.
Item {
    id: root
    required property var shell
    property string name: ""
    property string source: ""
    property string fallback: ""
    property int size: 18
    readonly property bool symbolic: /-symbolic(\.\w+)?$/.test(source !== "" ? source : name)
    readonly property bool nameMissing: source === "" && themed.status !== Image.Ready && themed.status !== Image.Loading

    width: size
    height: size

    IconImage {
        id: themed
        anchors.fill: parent
        visible: root.source === "" || root.symbolic
        name: root.source === "" ? root.name : ""
        source: root.symbolic ? root.source : ""
        sourceSize: Qt.size(root.size, root.size)
        color: root.symbolic ? root.shell.text : "transparent"
    }
    Image {
        id: picture
        anchors.fill: parent
        visible: !themed.visible || root.nameMissing
        source: root.source !== "" ? (root.symbolic ? "" : root.source) : root.nameMissing ? root.fallback : ""
        sourceSize: Qt.size(Math.ceil(root.size * Screen.devicePixelRatio), Math.ceil(root.size * Screen.devicePixelRatio))
        fillMode: Image.PreserveAspectFit
        smooth: true
    }
    IconImage {
        anchors.fill: parent
        visible: root.nameMissing && root.fallback === "" || picture.status === Image.Error
        name: "application-x-executable"
        sourceSize: Qt.size(root.size, root.size)
        color: "transparent"
    }
}
