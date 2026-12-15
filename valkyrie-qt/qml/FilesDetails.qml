import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.impl

// The right-hand side of Files: the open folder, or what is selected. `info` is the JSON from
// FilesModel.details(): a folder (with what it holds, as a ring), a file, or a note.
Flickable {
    id: root
    required property var shell
    property var info: ({})
    /// The FilesModel, for video thumbnails.
    property var browser: null

    contentHeight: column.implicitHeight + 32
    clip: true
    boundsBehavior: Flickable.StopAtBounds

    ColumnLayout {
        id: column
        x: 14
        y: 18
        width: root.width - 28
        spacing: 10

        FilesPreview {
            Layout.alignment: Qt.AlignHCenter
            visible: root.info.kind === "folder" || root.info.kind === "file"
            shell: root.shell
            browser: root.browser
            item: root.info.item || ({})
            size: 128
        }
        IconImage {
            Layout.alignment: Qt.AlignHCenter
            visible: root.info.kind === "note"
            name: root.info.icon || ""
            Layout.preferredWidth: 96
            Layout.preferredHeight: 96
            sourceSize: Qt.size(96, 96)
        }
        Text {
            Layout.fillWidth: true
            Layout.topMargin: 4
            text: root.info.name || ""
            color: root.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(15 * root.shell.textScale)
            font.weight: Font.Bold
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideMiddle
        }
        Text {
            Layout.fillWidth: true
            visible: text !== ""
            text: root.info.note || ""
            color: root.shell.dim
            font.family: "Inter"
            font.pixelSize: Math.round(12 * root.shell.textScale)
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WrapAnywhere
        }

        // A file: what kind, how big.
        Rectangle {
            Layout.fillWidth: true
            visible: root.info.kind === "file"
            implicitHeight: fileColumn.implicitHeight + 24
            radius: 14
            color: root.shell.alpha(root.shell.raised, 0.8)
            ColumnLayout {
                id: fileColumn
                anchors.fill: parent
                anchors.margins: 12
                spacing: 4
                Text {
                    Layout.fillWidth: true
                    text: root.info.what || ""
                    color: root.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * root.shell.textScale)
                    wrapMode: Text.WordWrap
                }
                Text {
                    text: root.info.size || ""
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(15 * root.shell.textScale)
                    font.weight: Font.Bold
                }
            }
        }

        // A folder: what it holds.
        Rectangle {
            Layout.fillWidth: true
            visible: root.info.kind === "folder"
            implicitHeight: contents.implicitHeight + 24
            radius: 14
            color: root.shell.alpha(root.shell.raised, 0.8)
            ColumnLayout {
                id: contents
                anchors.fill: parent
                anchors.margins: 12
                spacing: 6
                Text {
                    text: root.shell.tr("Contents")
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(14 * root.shell.textScale)
                    font.weight: Font.Bold
                }
                Canvas {
                    id: ring
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: 150
                    Layout.preferredHeight: 150
                    property var counts: root.info.counts || []
                    property int total: root.info.total || 0
                    onCountsChanged: requestPaint()
                    onPaint: {
                        const ctx = getContext("2d")
                        ctx.reset()
                        const cx = width / 2, cy = height / 2, radius = Math.min(cx, cy) - 10
                        ctx.lineWidth = 12
                        ctx.strokeStyle = root.shell.alpha(root.shell.text, 0.12)
                        ctx.beginPath()
                        ctx.arc(cx, cy, radius, 0, 2 * Math.PI)
                        ctx.stroke()
                        let start = -Math.PI / 2
                        for (const c of counts) {
                            const end = start + 2 * Math.PI * c.count / Math.max(1, total)
                            ctx.strokeStyle = c.colour
                            ctx.beginPath()
                            ctx.arc(cx, cy, radius, start, end)
                            ctx.stroke()
                            start = end
                        }
                    }
                    Column {
                        anchors.centerIn: parent
                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: root.info.counting ? "…" : ring.total
                            color: root.shell.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(24 * root.shell.textScale)
                            font.weight: Font.Bold
                        }
                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: root.shell.tr(root.info.counting ? "counting" : "items")
                            color: root.shell.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(11 * root.shell.textScale)
                        }
                    }
                }
                Repeater {
                    model: root.info.counts || []
                    delegate: RowLayout {
                        id: countRow
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: 8
                        Rectangle { implicitWidth: 10; implicitHeight: 10; radius: 5; color: countRow.modelData.colour }
                        Text {
                            Layout.fillWidth: true
                            text: countRow.modelData.label
                            color: root.shell.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * root.shell.textScale)
                        }
                        Text {
                            text: countRow.modelData.percent + "%"
                            color: root.shell.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * root.shell.textScale)
                        }
                    }
                }
            }
        }
    }
}
