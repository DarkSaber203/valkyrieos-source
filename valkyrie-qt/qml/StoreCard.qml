import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic

// One app in a Store grid: icon, name, summary, where it comes from, and a button.
Rectangle {
    id: card
    required property var shell
    required property var app
    property var progress: null
    signal opened()
    signal install()
    signal launch()

    radius: 14
    color: mouse.containsMouse ? shell.alpha(shell.raised, 0.85) : shell.alpha(shell.raised, 0.55)
    border.width: shell.contrast ? 2 : 1
    border.color: shell.contrast ? shell.text : shell.alpha(shell.border, 0.6)
    scale: mouse.pressed ? 0.98 : 1
    Behavior on scale { NumberAnimation { duration: 100 } }
    Behavior on color { ColorAnimation { duration: 120 } }

    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        onClicked: card.opened()
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: 14
        spacing: 14

        StoreIcon {
            Layout.alignment: Qt.AlignTop
            icon: card.app.icon
            size: 56
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 3
            Text {
                Layout.fillWidth: true
                text: card.app.name
                color: card.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(14 * card.shell.textScale)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                Layout.fillHeight: true
                text: card.app.summary || (card.app.version ? card.app.version : "")
                color: card.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * card.shell.textScale)
                wrapMode: Text.WordWrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Text {
                    Layout.fillWidth: true
                    text: [card.app.sourceName, card.app.package, card.app.outOfDate ? card.shell.tr("out of date") : ""]
                        .filter(s => !!s).join("  ·  ")
                    color: card.app.source === "aur" ? "#EBCB8B" : card.shell.alpha(card.shell.dim, 0.85)
                    font.family: "Inter"
                    font.pixelSize: Math.round(11 * card.shell.textScale)
                    elide: Text.ElideRight
                }
                StoreButton {
                    shell: card.shell
                    primary: !card.app.installed
                    // Installed programs with no window (terminal tools) have nothing to open.
                    busy: card.app.working !== "" || (card.app.installed && !card.app.canOpen)
                    text: card.app.working === "install" ? card.shell.tr("Installing…")
                        : card.app.working === "remove" ? card.shell.tr("Removing…")
                        : !card.app.installed ? card.shell.tr("Install")
                        : card.app.canOpen ? card.shell.tr("Open") : card.shell.tr("Installed")
                    onClicked: card.app.installed ? card.launch() : card.install()
                }
            }
            RowLayout {
                Layout.fillWidth: true
                visible: !!card.app.working
                spacing: 8
                StoreProgress {
                    Layout.fillWidth: true
                    shell: card.shell
                    active: !!card.app.working
                    percent: card.progress ? card.progress.percent : null
                }
                Text {
                    text: (card.progress ? card.progress.displayPercent : 0) + "%"
                    color: card.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(11 * card.shell.textScale)
                }
            }
        }
    }
}
