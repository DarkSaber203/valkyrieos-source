import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// The top of a ValkyrieOS window: drag it to move the window, double-click to maximise, and the
// minimise, maximise and close buttons on the right. What is put inside goes in the middle.
Item {
    id: root
    required property var shell
    required property var window
    property string title: ""
    property string iconName: ""
    default property alias middle: centre.data

    implicitHeight: 52

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton
        onPressed: root.window.startSystemMove()
        onDoubleClicked: root.toggleMaximized()
    }

    function toggleMaximized() {
        if (window.visibility === Window.Maximized)
            window.showNormal()
        else
            window.showMaximized()
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        anchors.topMargin: 10
        anchors.bottomMargin: 6
        spacing: 10

        Rectangle {
            visible: root.title !== "" || root.iconName !== ""
            Layout.preferredHeight: 34
            Layout.preferredWidth: titleRow.implicitWidth + 28
            radius: 12
            color: root.shell.alpha(root.shell.raised, 0.9)
            Row {
                id: titleRow
                anchors.centerIn: parent
                spacing: 8
                IconImage {
                    anchors.verticalCenter: parent.verticalCenter
                    name: root.iconName
                    width: 18; height: 18
                    sourceSize: Qt.size(18, 18)
                    visible: root.iconName !== ""
                }
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.title
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * root.shell.textScale)
                    font.weight: Font.DemiBold
                }
            }
        }
        Item {
            id: centre
            Layout.fillWidth: true
            Layout.fillHeight: true
        }
        Repeater {
            model: [
                { glyph: "minimize", tip: "Minimize", run: () => root.window.showMinimized() },
                { glyph: root.window.visibility === Window.Maximized ? "restore" : "maximize",
                  tip: "Maximize", run: () => root.toggleMaximized() },
                { glyph: "close", tip: "Close", run: () => root.window.close(), close: true },
            ]
            delegate: Rectangle {
                id: windowButton
                required property var modelData
                Layout.preferredWidth: 26
                Layout.preferredHeight: 26
                radius: 13
                color: !area.containsMouse ? "transparent"
                    : modelData.close ? "#BF616A" : root.shell.alpha(root.shell.accent, 0.16)
                scale: area.pressed ? 0.94 : area.containsMouse ? 1.14 : 1
                Behavior on scale { NumberAnimation { duration: 120 } }
                // Drawn here, not taken from the icon theme: themes draw these very differently
                // (Breeze's minimise and maximise are chevrons), and they should look the same anywhere.
                Canvas {
                    id: glyph
                    anchors.centerIn: parent
                    width: 16; height: 16
                    readonly property string kind: windowButton.modelData.glyph
                    readonly property color ink: area.containsMouse && windowButton.modelData.close ? "#ECEFF4" : root.shell.text
                    onKindChanged: requestPaint()
                    onInkChanged: requestPaint()
                    onPaint: {
                        const c = getContext("2d")
                        c.reset()
                        c.strokeStyle = ink
                        c.lineWidth = 1.5
                        c.lineCap = "round"
                        c.lineJoin = "round"
                        c.beginPath()
                        if (kind === "minimize") {
                            c.moveTo(3.5, 8.5); c.lineTo(12.5, 8.5)
                        } else if (kind === "maximize") {
                            c.roundedRect(3.5, 3.5, 9, 9, 2, 2)
                        } else if (kind === "restore") {
                            c.roundedRect(3.5, 5.5, 7, 7, 1.5, 1.5)
                            c.moveTo(5.5, 3.5); c.lineTo(10.5, 3.5)
                            c.quadraticCurveTo(12.5, 3.5, 12.5, 5.5); c.lineTo(12.5, 10.5)
                        } else {
                            c.moveTo(4, 4); c.lineTo(12, 12)
                            c.moveTo(12, 4); c.lineTo(4, 12)
                        }
                        c.stroke()
                    }
                }
                MouseArea {
                    id: area
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: windowButton.modelData.run()
                }
                Accessible.role: Accessible.Button
                Accessible.name: root.shell.tr(modelData.tip)
            }
        }
    }
}
