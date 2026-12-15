import QtQuick
import QtQuick.Controls.impl

// An app's icon: a picture from the catalogue ("file://…") or a name from the icon theme. A
// picture that cannot be read falls back to a parcel.
Item {
    id: root
    property string icon: ""
    property int size: 48

    implicitWidth: size
    implicitHeight: size

    readonly property bool isFile: icon.startsWith("file://") || icon.startsWith("/")

    Image {
        id: picture
        anchors.fill: parent
        visible: root.isFile && status === Image.Ready
        source: !root.isFile ? "" : root.icon.startsWith("/") ? "file://" + root.icon : root.icon
        sourceSize: Qt.size(root.size * 2, root.size * 2)
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        smooth: true
        mipmap: true
    }
    IconImage {
        anchors.fill: parent
        visible: !picture.visible
        name: !root.isFile && root.icon !== "" ? root.icon
            : (picture.status === Image.Loading ? "" : "package-x-generic")
        sourceSize: Qt.size(root.size, root.size)
    }
}
