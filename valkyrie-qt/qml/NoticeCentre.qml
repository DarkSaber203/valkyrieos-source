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
    required property var updateList
    required property var history
    scope: "valkyrie-notification-centre"
    spot: service.spot
    fromEnd: true
    quits: false
    panelWidth: Math.min(412, Math.max(260, width - 16))
    panelHeight: column.implicitHeight + 32
    property bool finding: false
    property bool urgentOnly: false
    property bool calendarOpen: win.height >= 640
    readonly property string query: finding ? filterField.text.trim().toLocaleLowerCase() : ""
    readonly property var matches: {
        const words = win.query.split(/\s+/).filter(word => word.length > 0)
        return win.history.filter(item => {
            if (win.finding && win.urgentOnly && !item.critical) return false
            if (words.length === 0) return true
            const text = [item.sender, item.appKey, item.title, item.body].join(" ").toLocaleLowerCase()
            return words.every(word => text.includes(word))
        })
    }
    ListModel { id: notices }
    property bool ready: false
    Component.onCompleted: {
        ready = true
        win.updateList(notices, win.matches)
    }
    onMatchesChanged: if (ready) win.updateList(notices, win.matches)
    function search(on) {
        finding = on
        if (on) {
            filterField.forceActiveFocus()
            filterField.selectAll()
        } else {
            filterField.clear()
            urgentOnly = false
        }
    }
    Shortcut { sequence: "Ctrl+F"; onActivated: win.search(true) }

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
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
            PanelButton {
                shell: win.shell
                iconName: "system-search-symbolic"
                active: win.finding
                Accessible.name: win.tr("Search notifications")
                onClicked: win.search(!win.finding)
            }
            StoreButton {
                shell: win.shell
                text: win.tr("Clear all")
                enabled: win.history.length > 0 && !win.finding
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

        RowLayout {
            id: searchRow
            visible: win.finding
            Layout.fillWidth: true
            SettingsField {
                id: filterField
                shell: win.shell
                Layout.fillWidth: true
                Layout.minimumWidth: 40
                placeholderText: win.tr("Search apps and messages")
                onTextChanged: list.positionViewAtBeginning()
            }
            PanelButton {
                shell: win.shell
                text: win.tr("Critical")
                active: win.urgentOnly
                Accessible.checkable: true
                Accessible.checked: active
                onClicked: { win.urgentOnly = !win.urgentOnly; list.positionViewAtBeginning() }
            }
        }
        RowLayout {
            id: dateRow
            visible: !win.finding
            Layout.fillWidth: true
            Text {
                text: Qt.formatDate(new Date(), "dddd, d MMMM")
                color: win.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(15 * win.shell.textScale)
                font.weight: Font.Bold
                Layout.fillWidth: true
                elide: Text.ElideRight
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: { win.calendarOpen = true; calendar.today() }
                }
                Accessible.role: Accessible.Button
                Accessible.name: win.tr("Go to today")
            }
            PanelButton {
                shell: win.shell
                iconName: win.calendarOpen ? "go-up-symbolic" : "go-down-symbolic"
                Accessible.name: win.tr(win.calendarOpen ? "Hide calendar" : "Show calendar")
                onClicked: win.calendarOpen = !win.calendarOpen
            }
        }
        MonthCalendar {
            id: calendar
            visible: !win.finding && win.calendarOpen
            Layout.fillWidth: true
            shell: win.shell
        }

        Rectangle {
            id: secondClock
            visible: !win.finding && win.service.secondaryTimezone !== ""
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
                elide: Text.ElideRight
                Layout.fillWidth: true
            }
            PanelButton {
                id: timerButton
                shell: win.shell
                iconName: "preferences-system-time-symbolic"
                text: win.shell.quietMinutes > 0 ? win.shell.quietMinutes + " " + win.tr("min left") : win.tr("Timer")
                active: win.shell.quietMinutes > 0
                onClicked: centreMenu.show(centreMenu.quietTimers(), timerButton, 0, height)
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
            Layout.preferredHeight: Math.max(54, Math.min(count ? contentHeight : empty.implicitHeight,
                                                         win.finding || !win.calendarOpen ? 580 : 380, room))
            // What the screen has left above the taskbar once the rest of the panel is there.
            readonly property real room: win.height - win.gap - (win.place ? win.place.above : 64) - 10 - 32
                                         - heading.implicitHeight - quietRow.implicitHeight - 3 * column.spacing
                                         - (win.finding ? searchRow.implicitHeight : dateRow.implicitHeight)
                                         - (calendar.visible ? calendar.implicitHeight + column.spacing : 0)
                                         - (secondClock.visible ? secondClock.implicitHeight + column.spacing : 0)
            clip: true
            spacing: 8
            boundsBehavior: Flickable.StopAtBounds
            model: notices
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            delegate: NoticeCard {
                id: entry
                required property var model
                required property int index
                width: ListView.view.width
                shell: win.shell
                notice: model
                onDismissed: win.service.remove(model.id)
                onActivated: expanded = !expanded
                onMenu: (x, y) => {
                    const id = model.id, app = model.appKey, blocked = model.blocked, keeping = model.keeping
                    const text = ((model.title || "") + "\n" + (model.body || "")).trim()
                    centreMenu.show([
                        { text: win.tr("Remove"), icon: "edit-delete-symbolic", run: () => win.service.remove(id) },
                        { text: win.tr("Remove all from this app"), icon: "edit-clear-symbolic", run: () => win.service.removeApp(app) },
                        { text: win.tr("Copy text"), icon: "edit-copy-symbolic", run: () => win.service.copy(text) },
                        { separator: true },
                        { text: win.tr(blocked ? "Allow alerts from this app" : "Block alerts from this app"),
                          icon: "valkyrie-bell-off-symbolic", run: () => win.service.blockApp(id, !blocked) },
                        { text: win.tr(keeping ? "Stop saving messages from this app" : "Save new messages from this app"),
                          icon: "document-open-recent-symbolic", run: () => win.service.keepApp(id, !keeping) },
                        { separator: true },
                        { text: win.tr("Clear all"), icon: "edit-clear-all-symbolic", danger: true, run: () => win.service.clear() },
                    ], entry, x, y)
                }
            }
            ColumnLayout {
                id: empty
                visible: list.count === 0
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
                    text: win.tr(win.history.length ? "No matching notifications" : "No notifications")
                    color: win.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * win.shell.textScale)
                }
                Item { Layout.preferredHeight: 18 }
            }
        }
    }
}
