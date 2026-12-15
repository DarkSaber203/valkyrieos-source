import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// The notification centre, above the taskbar's clock: today and the month, Do not disturb,
// and everything that has arrived. It stays part of the service: closing only hides it.
PanelWindow {
    id: win
    required property var service
    required property var notices
    required property var history
    scope: "valkyrie-notification-centre"
    spot: service.spot
    fromEnd: true
    quits: false
    panelWidth: 412
    panelHeight: column.implicitHeight + 32

    // Not "menu": inside a card that is the card's own signal.
    ValkyrieMenu { id: centreMenu; shell: win.shell }
    function tr(text) { return win.shell.tr(text) }

    function panelMenu(item, x, y) {
        centreMenu.show([
            { text: tr(win.service.quiet ? "Turn off Do not disturb" : "Do not disturb"), icon: "valkyrie-bell-off-symbolic",
              run: () => win.service.setDoNotDisturb(!win.service.quiet) },
            { text: tr("Notification settings"), icon: "emblem-system-symbolic",
              run: () => { win.close(); win.shell.run("valkyrie-settings", "notifications") } },
            { separator: true },
            { text: tr("Clear all"), icon: "edit-clear-all-symbolic", danger: true, run: () => win.service.clear() },
        ], item, x, y)
    }

    // A right click anywhere on the panel that is not a notification.
    MouseArea {
        id: background
        anchors.fill: parent
        acceptedButtons: Qt.RightButton
        onClicked: (event) => win.panelMenu(background, event.x, event.y)
    }

    ColumnLayout {
        id: column
        anchors.fill: parent
        anchors.margins: 16
        spacing: 10

        RowLayout {
            id: heading
            Layout.fillWidth: true
            spacing: 10
            Text {
                text: win.tr("Notifications")
                color: win.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(15 * win.shell.textScale)
                font.weight: Font.DemiBold
                Layout.fillWidth: true
            }
            StoreButton {
                shell: win.shell
                text: win.tr("Clear all")
                enabled: win.history.length > 0
                opacity: enabled ? 1 : 0.5
                onClicked: win.service.clear()
            }
            Rectangle {
                Layout.preferredWidth: 26; Layout.preferredHeight: 26
                radius: 13
                color: closeArea.containsMouse ? win.shell.alpha(win.shell.raised, 0.9) : "transparent"
                IconImage {
                    anchors.centerIn: parent
                    name: "window-close-symbolic"
                    width: 14; height: 14
                    sourceSize: Qt.size(14, 14)
                    color: win.shell.text
                }
                MouseArea {
                    id: closeArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: win.close()
                }
                Accessible.role: Accessible.Button
                Accessible.name: win.tr("Close")
            }
        }

        // Today in words; clicking it brings the calendar back to today.
        Text {
            id: todayText
            text: Qt.formatDate(new Date(), "dddd, d MMMM")
            color: win.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(15 * win.shell.textScale)
            font.weight: Font.Bold
            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: calendar.today()
            }
            Accessible.role: Accessible.Button
            Accessible.name: win.tr("Go to today")
        }
        MonthCalendar {
            id: calendar
            Layout.fillWidth: true
            shell: win.shell
        }

        Rectangle {
            visible: win.service.secondaryTimezone !== ""
            Layout.fillWidth: true
            implicitHeight: 42
            radius: 10
            color: win.shell.alpha(win.shell.raised, 0.7)
            border.color: win.shell.border
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 8
                Text {
                    text: win.tr("Second time zone") + " · " + win.service.secondaryTimezone
                    color: win.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(11 * win.shell.textScale)
                    elide: Text.ElideMiddle
                    Layout.fillWidth: true
                }
                Text {
                    text: win.service.secondaryTime
                    color: win.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(12 * win.shell.textScale)
                    font.weight: Font.DemiBold
                }
            }
            Accessible.name: win.tr("Second time zone") + ": " + win.service.secondaryTimezone + ", " + win.service.secondaryTime
        }

        RowLayout {
            id: quietRow
            Layout.fillWidth: true
            Text {
                text: win.tr("Do not disturb")
                color: win.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * win.shell.textScale)
                font.weight: Font.DemiBold
                Layout.fillWidth: true
            }
            Switch {
                id: quiet
                checked: win.service.quiet
                onToggled: win.service.setDoNotDisturb(checked)
                Accessible.name: win.tr("Do not disturb")
                indicator: Rectangle {
                    implicitWidth: 44
                    implicitHeight: 24
                    x: quiet.leftPadding
                    y: parent.height / 2 - height / 2
                    radius: 12
                    color: quiet.checked ? win.shell.accent : win.shell.border
                    Behavior on color { ColorAnimation { duration: 150 } }
                    Rectangle {
                        x: quiet.checked ? parent.width - width - 3 : 3
                        y: 3
                        width: 18; height: 18
                        radius: 9
                        color: "#ECEFF4"
                        Behavior on x { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }
                    }
                }
            }
        }

        ListView {
            id: list
            Layout.fillWidth: true
            // As tall as the notifications need, up to a point, then they scroll.
            Layout.preferredHeight: win.history.length ? Math.max(60, Math.min(contentHeight, 380, room)) : empty.implicitHeight
            // What the screen has left above the taskbar once the rest of the panel is there.
            readonly property real room: win.height - win.gap - (win.place ? win.place.above : 64) - 10 - 32
                                         - heading.height - todayText.height - calendar.height - quietRow.height - 4 * column.spacing
            clip: true
            spacing: 8
            boundsBehavior: Flickable.StopAtBounds
            model: win.notices
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            delegate: NoticeCard {
                id: entry
                required property var model
                required property int index
                width: ListView.view.width
                shell: win.shell
                notice: model
                onDismissed: win.service.remove(model.id)
                onActivated: {}
                onMenu: (x, y) => {
                    const id = model.id, app = model.app
                    const text = ((model.title || "") + "\n" + (model.body || "")).trim()
                    centreMenu.show([
                        { text: win.tr("Remove"), icon: "edit-delete-symbolic", run: () => win.service.remove(id) },
                        { text: win.tr("Remove all from this app"), icon: "edit-clear-symbolic", run: () => win.service.removeApp(app) },
                        { text: win.tr("Copy text"), icon: "edit-copy-symbolic", run: () => win.service.copy(text) },
                        { separator: true },
                        { text: win.tr("Clear all"), icon: "edit-clear-all-symbolic", danger: true, run: () => win.service.clear() },
                    ], entry, x, y)
                }
            }
            ColumnLayout {
                id: empty
                visible: win.history.length === 0
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: 8
                Item { Layout.preferredHeight: 18 }
                IconImage {
                    Layout.alignment: Qt.AlignHCenter
                    name: "valkyrie-bell-symbolic"
                    Layout.preferredWidth: 40
                    Layout.preferredHeight: 40
                    sourceSize: Qt.size(40, 40)
                    color: win.shell.dim
                }
                Text {
                    Layout.alignment: Qt.AlignHCenter
                    text: win.tr("No notifications")
                    color: win.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * win.shell.textScale)
                }
                Item { Layout.preferredHeight: 18 }
            }
        }
    }
}
