import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import QtQml.Models
import org.kde.layershell as LayerShell
import Valkyrie

// The apps menu and the power menu, hosted by a resident process so opening is instant.
// Clicking outside, Escape or running the launcher again closes it.
QtObject {
    id: root

    property Shell theme: Shell { id: look }
    // Instantiator.object is typed as QObject, but the delegate is a Window.
    readonly property var panelObject: panelMaker.object
    property LauncherModel service: LauncherModel {
        id: launcher
        onOpenChanged: {
            if (open) {
                look.reload()
                panelMaker.active = true
            } else if (root.panelObject) {
                root.panelObject.close()
            }
        }
    }

    function panelGone() {
        panelMaker.active = false
        if (launcher.open)
            Qt.callLater(() => panelMaker.active = true)
    }

    property Instantiator panelWindow: Instantiator {
        id: panelMaker
        active: launcher.open
        delegate: Window {
            id: win
            color: "transparent"
            visible: true

            LayerShell.Window.scope: "valkyrie-launcher"
            LayerShell.Window.layer: LayerShell.Window.LayerOverlay
            LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
                                       | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
            LayerShell.Window.exclusionZone: -1
            LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

            ValkyrieMenu { id: menu; shell: look }

            function tr(text) { return look.tr(text) }

            readonly property int gap: 8
            readonly property var spot: launcher.spot ? JSON.parse(launcher.spot) : null
            readonly property var apps: JSON.parse(launcher.apps || "[]")
            readonly property var pinned: JSON.parse(launcher.pinned || "[]")
            readonly property var favorites: JSON.parse(launcher.favorites || "[]")
            readonly property var groups: JSON.parse(launcher.groups || "[]")
            readonly property var places: JSON.parse(launcher.places || "[]")
            property string confirmAction: ""
            property int confirmSeconds: 5
            readonly property string confirmName: tr(confirmAction === "shutdown" ? "Shut Down"
                : confirmAction === "restart" ? "Reboot"
                : confirmAction === "logout" ? "Log Out"
                : confirmAction === "switch-user" ? "Switch User" : "Suspend")

            Connections {
                target: launcher
                function onFavoritesChanged() { win.refill() }
                function onAppsChanged() { win.refill() }
            }

            // Grows in immediately; shrinks back cleanly when closing.
            property bool shown: false
            property bool leaving: false
            Component.onCompleted: {
                section = favorites.some(id => apps.some(a => a.id === id)) ? "favorites" : "all"
                refill()
                Qt.callLater(() => { if (!leaving) shown = true })
            }

            function close() {
                if (leaving)
                    return
                leaving = true
                confirmTimer.stop()
                shown = false
                launcher.closePanel()
                quitting.start()
            }
            Timer { id: quitting; interval: 110; onTriggered: root.panelGone() }

            // Lock is immediate. Other session-ending actions get a five-second grace period.
            function leave(how) {
                if (how === "lock") {
                    commitLeave(how)
                    return
                }
                confirmAction = how
                confirmSeconds = 5
                confirmTimer.restart()
                settling.restart()
                goButton.forceActiveFocus()
            }
            function cancelLeave() {
                confirmTimer.stop()
                confirmAction = ""
                confirmSeconds = 5
                if (!launcher.power)
                    search.forceActiveFocus()
            }
            function commitLeave(how) {
                confirmTimer.stop()
                confirmAction = ""
                win.visible = false
                launcher.leave(how)
                root.panelGone()
            }

            // The panel just changed under the pointer: the second click of a double-click must
            // neither cancel the action nor confirm it.
            Timer { id: settling; interval: 500 }

            Timer {
                id: confirmTimer
                interval: 1000
                repeat: true
                onTriggered: {
                    if (win.confirmSeconds <= 1) {
                        const action = win.confirmAction
                        win.commitLeave(action)
                    } else {
                        win.confirmSeconds -= 1
                    }
                }
            }

            Shortcut { sequence: "Escape"; onActivated: win.confirmAction !== "" ? win.cancelLeave() : win.close() }

            // The screen behind the menu stays as it is (no dimming); a click on it closes the menu.
            MouseArea { anchors.fill: parent; onClicked: if (!settling.running) win.close() }

            Rectangle {
                id: panel
                width: win.confirmAction !== "" ? 500 : launcher.power ? powerRow.implicitWidth + 36 : 740
                height: win.confirmAction !== "" ? 320 : launcher.power ? powerRow.implicitHeight + 36 : 540
                x: win.spot ? (launcher.power ? win.width - win.spot.right - width : win.spot.left) : (win.width - width) / 2
                y: win.spot ? win.height - win.gap - win.spot.above - height
                            : launcher.power ? (win.height - height) / 2 : win.height - 96 - height
                radius: launcher.power ? 24 : 20
                color: look.alpha(look.bg, look.windowOpacity)
                border.width: look.contrast ? 2 : 1
                border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
                transformOrigin: launcher.power ? Item.BottomRight : Item.BottomLeft
                scale: win.shown ? 1 : 0.94
                opacity: win.shown ? 1 : 0
                Behavior on scale {
                    NumberAnimation { duration: win.leaving ? 100 : 130; easing.type: win.leaving ? Easing.InCubic : Easing.OutCubic }
                }
                Behavior on opacity { NumberAnimation { duration: win.leaving ? 100 : 110 } }
        // Clicks on the menu itself do not reach the screen behind it.
        MouseArea { anchors.fill: parent }

        // Power menu shortcuts. Lock remains immediate; all other choices enter the grace screen.
        Row {
            id: powerRow
            visible: launcher.power && win.confirmAction === ""
            anchors.centerIn: parent
            spacing: 12
            Repeater {
                model: [
                    ["Lock", "system-lock-screen-symbolic", "lock"],
                    ["Suspend", "weather-clear-night-symbolic", "suspend"],
                    ["Reboot", "system-reboot-symbolic", "restart"],
                    ["Shut Down", "system-shutdown-symbolic", "shutdown"],
                    ["Log Out", "system-log-out-symbolic", "logout"],
                    ["Switch User", "system-users-symbolic", "switch-user"],
                ]
                delegate: Rectangle {
                    id: choice
                    required property var modelData
                    width: 100
                    height: 100
                    radius: 16
                    color: look.alpha(look.raised, choiceArea.containsMouse || activeFocus ? 1 : 0.7)
                    border.width: activeFocus ? 2 : 0
                    border.color: look.accent
                    activeFocusOnTab: true
                    transform: Translate { y: choiceArea.containsMouse ? -2 : 0 }
                    Column {
                        anchors.centerIn: parent
                        spacing: 8
                        IconImage {
                            anchors.horizontalCenter: parent.horizontalCenter
                            name: choice.modelData[1]
                            width: 36; height: 36
                            sourceSize: Qt.size(36, 36)
                            color: look.text
                            scale: choiceArea.containsMouse ? 1.12 : 1
                            Behavior on scale { NumberAnimation { duration: 120 } }
                        }
                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: win.tr(choice.modelData[0])
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                        }
                    }
                    MouseArea {
                        id: choiceArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: win.leave(choice.modelData[2])
                    }
                    Keys.onReturnPressed: win.leave(modelData[2])
                    Keys.onSpacePressed: win.leave(modelData[2])
                    Keys.onLeftPressed: nextItemInFocusChain(false).forceActiveFocus()
                    Keys.onRightPressed: nextItemInFocusChain(true).forceActiveFocus()
                    Accessible.role: Accessible.Button
                    Accessible.name: modelData[0]
                    Component.onCompleted: if (modelData[2] === "lock" && launcher.power) forceActiveFocus()
                }
            }
        }

        // A selected power action waits five seconds, from the power menu and from the buttons in
        // the apps menu alike. The person can go ahead at once, cancel, or switch directly to
        // another action without leaving the countdown screen.
        ColumnLayout {
            visible: win.confirmAction !== ""
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10
            Text {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                text: win.tr("Preparing to") + " " + win.confirmName
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(18 * look.textScale)
                font.weight: Font.DemiBold
                Layout.topMargin: 10
            }
            Text {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                text: win.tr("This action starts in") + " " + win.confirmSeconds + " " + win.tr("seconds")
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(14 * look.textScale)
            }
            Text {
                Layout.fillWidth: true
                visible: win.confirmAction === "switch-user"
                horizontalAlignment: Text.AlignHCenter
                text: win.tr("Your current session will end and return to sign-in.")
                color: look.dim
                wrapMode: Text.WordWrap
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
            }
            Item { Layout.fillHeight: true }
            Text {
                text: win.tr("Choose a different action")
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
            }
            Flow {
                Layout.fillWidth: true
                spacing: 6
                Repeater {
                    model: [
                        ["Shut Down", "system-shutdown-symbolic", "shutdown"],
                        ["Reboot", "system-reboot-symbolic", "restart"],
                        ["Log Out", "system-log-out-symbolic", "logout"],
                        ["Switch User", "system-users-symbolic", "switch-user"],
                        ["Suspend", "weather-clear-night-symbolic", "suspend"],
                    ]
                    delegate: Rectangle {
                        id: alternate
                        required property var modelData
                        width: 106
                        height: 34
                        radius: 9
                        color: altMouse.containsMouse ? look.alpha(look.accent, 0.22) : look.alpha(look.raised, 0.75)
                        border.width: win.confirmAction === modelData[2] ? 1 : 0
                        border.color: look.accent
                        Row {
                            anchors.centerIn: parent
                            spacing: 5
                            IconImage { anchors.verticalCenter: parent.verticalCenter; name: alternate.modelData[1]; width: 14; height: 14; sourceSize: Qt.size(14, 14); color: look.text }
                            Text { anchors.verticalCenter: parent.verticalCenter; text: win.tr(alternate.modelData[0]); color: look.text; font.family: "Inter"; font.pixelSize: Math.round(11 * look.textScale) }
                        }
                        MouseArea {
                            id: altMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: if (!settling.running) win.leave(alternate.modelData[2])
                        }
                        Accessible.role: Accessible.Button
                        Accessible.name: modelData[0]
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                Rectangle {
                    Layout.preferredWidth: 112
                    Layout.preferredHeight: 36
                    radius: 9
                    color: cancelArea.containsMouse ? look.alpha(look.raised, 1) : look.alpha(look.raised, 0.75)
                    Text { anchors.centerIn: parent; text: win.tr("Cancel"); color: look.text; font.family: "Inter"; font.pixelSize: Math.round(13 * look.textScale) }
                    MouseArea { id: cancelArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: if (!settling.running) win.cancelLeave() }
                    Accessible.role: Accessible.Button
                    Accessible.name: win.tr("Cancel")
                }
                Rectangle {
                    id: goButton
                    Layout.preferredWidth: Math.max(112, goText.implicitWidth + 28)
                    Layout.preferredHeight: 36
                    radius: 9
                    color: goArea.containsMouse ? Qt.lighter(look.accent, 1.1) : look.accent
                    border.width: activeFocus ? 2 : 0
                    border.color: look.text
                    activeFocusOnTab: true
                    Text { id: goText; anchors.centerIn: parent; text: win.confirmName; color: look.accentInk; font.family: "Inter"; font.pixelSize: Math.round(13 * look.textScale); font.weight: Font.DemiBold }
                    MouseArea { id: goArea; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: if (!settling.running) win.commitLeave(win.confirmAction) }
                    // Not while a key is held down from choosing the action.
                    Keys.onPressed: event => {
                        if (!event.isAutoRepeat && [Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].includes(event.key)) {
                            event.accepted = true
                            win.commitLeave(win.confirmAction)
                        }
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: win.confirmName
                }
            }
        }

        // The apps menu.
        ColumnLayout {
            visible: !launcher.power && win.confirmAction === ""
            anchors.fill: parent
            spacing: 0

            // Who is signed in, the search box and a way into Settings.
            RowLayout {
                Layout.fillWidth: true
                Layout.margins: 12
                Layout.leftMargin: 14
                Layout.rightMargin: 14
                spacing: 12
                AvatarCircle {
                    Layout.preferredWidth: 36
                    Layout.preferredHeight: 36
                    shell: look
                    size: 36
                    ringWidth: 2
                    avatarUrl: launcher.avatar
                    letters: launcher.initials
                    highlight: avatarArea.containsMouse
                    // Your picture opens your account in Settings.
                    MouseArea {
                        id: avatarArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: { look.run("valkyrie-settings", "users"); win.close() }
                    }
                    ToolTip.visible: avatarArea.containsMouse
                    ToolTip.delay: 500
                    ToolTip.text: win.tr("Your account")
                }
                Text {
                    text: launcher.person
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    font.weight: Font.DemiBold
                }
                TextField {
                    id: search
                    Layout.fillWidth: true
                    Layout.preferredHeight: 34
                    focus: !launcher.power
                    placeholderText: win.tr("Search…")
                    placeholderTextColor: look.dim
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    leftPadding: 36
                    selectByMouse: true
                    selectionColor: look.alpha(look.accent, 0.45)
                    background: Rectangle {
                        radius: 10
                        color: look.alpha(look.raised, 0.75)
                        border.width: search.activeFocus ? 2 : 1
                        border.color: search.activeFocus ? look.accent : look.alpha(look.border, 0.9)
                    }
                    IconImage {
                        anchors.left: parent.left
                        anchors.leftMargin: 11
                        anchors.verticalCenter: parent.verticalCenter
                        name: "system-search-symbolic"
                        width: 16; height: 16
                        sourceSize: Qt.size(16, 16)
                        color: look.dim
                    }
                    onTextChanged: { pages.currentIndex = 0; win.refill() }
                    // Enter starts the first match; Down goes into the list.
                    onAccepted: {
                        const idx = win.firstAppIndex()
                        if (idx >= 0)
                            win.open(shownApps.get(idx).appId)
                    }
                    Keys.onDownPressed: {
                        const idx = win.firstAppIndex()
                        if (idx >= 0) {
                            const view = win.gridded ? grid : list
                            view.currentIndex = idx
                            view.forceActiveFocus()
                        }
                    }
                    Keys.onEscapePressed: win.close()
                }
                PanelButton {
                    shell: look
                    iconName: "emblem-system-symbolic"
                    Accessible.name: win.tr("Settings")
                    onClicked: { look.run("valkyrie-settings", ""); win.close() }
                }
            }
            Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: look.alpha(look.border, 0.8) }

            StackLayout {
                id: pages
                Layout.fillWidth: true
                Layout.fillHeight: true

                // Groups on the left, apps on the right.
                RowLayout {
                    spacing: 0
                    Flickable {
                        Layout.preferredWidth: 190
                        Layout.fillHeight: true
                        contentHeight: side.implicitHeight + 20
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        ColumnLayout {
                            id: side
                            x: 8; y: 10
                            width: 174
                            spacing: 2
                            PanelButton {
                                shell: look
                                Layout.fillWidth: true
                                text: win.tr("Favorites")
                                iconName: "starred-symbolic"
                                active: win.section === "favorites" && search.text.trim() === ""
                                onClicked: win.choose("favorites")
                            }
                            PanelButton {
                                shell: look
                                Layout.fillWidth: true
                                text: win.tr("All Applications")
                                iconName: "view-app-grid-symbolic"
                                active: win.section === "all" && search.text.trim() === ""
                                onClicked: win.choose("all")
                            }
                            Rectangle { Layout.fillWidth: true; Layout.margins: 4; Layout.preferredHeight: 1; color: look.alpha(look.border, 0.8) }
                            Repeater {
                                model: win.groups
                                delegate: PanelButton {
                                    required property var modelData
                                    shell: look
                                    Layout.fillWidth: true
                                    text: win.tr(modelData[0])
                                    iconName: modelData[1]
                                    active: win.section === modelData[0] && search.text.trim() === ""
                                    onClicked: win.choose(modelData[0])
                                }
                            }
                        }
                    }
                    Rectangle { Layout.fillHeight: true; Layout.preferredWidth: 1; color: look.alpha(look.border, 0.8) }
                    ListView {
                        id: list
                        visible: !win.gridded
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.leftMargin: 8
                        Layout.rightMargin: 8
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        model: !win.gridded ? shownApps : null
                        keyNavigationEnabled: false
                        highlightMoveDuration: 0
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                        header: Item { height: 6 }
                        delegate: Item {
                            id: entryItem
                            required property int index
                            required property bool isHeader
                            required property string appId
                            required property string name
                            required property string comment
                            required property string icon
                            required property string letter
                            width: ListView.view ? ListView.view.width : 0
                            height: isHeader ? 28 : 52

                            RowLayout {
                                visible: entryItem.isHeader
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 10
                                anchors.topMargin: 6
                                spacing: 8
                                Text {
                                    text: entryItem.letter
                                    color: look.accent
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    font.weight: Font.Bold
                                }
                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 1
                                    color: look.alpha(look.border, 0.65)
                                }
                            }

                            LauncherRow {
                                id: appRow
                                visible: !entryItem.isHeader
                                anchors.fill: parent
                                shell: look
                                name: entryItem.name
                                comment: entryItem.comment
                                icon: entryItem.icon
                                current: !entryItem.isHeader && list.activeFocus && list.currentIndex === entryItem.index
                                onOpen: win.open(entryItem.appId)
                                onMenu: (x, y) => win.appMenu(entryItem.appId, appRow, x, y)
                            }
                        }
                        Keys.onReturnPressed: if (currentIndex >= 0 && !shownApps.get(currentIndex).isHeader) win.open(shownApps.get(currentIndex).appId)
                        Keys.onUpPressed: win.stepList(-1)
                        Keys.onDownPressed: win.stepList(1)
                        Keys.onMenuPressed: if (currentItem && currentIndex >= 0 && !shownApps.get(currentIndex).isHeader) win.appMenu(shownApps.get(currentIndex).appId, currentItem, 40, 30)

                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            y: 46
                            width: parent.width - 40
                            horizontalAlignment: Text.AlignHCenter
                            wrapMode: Text.WordWrap
                            visible: shownApps.count === 0
                            text: search.text.trim() !== "" ? win.tr("Nothing found")
                                : win.section === "favorites" ? win.tr("Add apps from their right-click menu and they will be here.")
                                : win.tr("Nothing here")
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                        }
                    }
                    // A group (Games, Office...): one A–Z run of icons in rows, no letter headings.
                    GridView {
                        id: grid
                        visible: win.gridded
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.leftMargin: 8
                        Layout.rightMargin: 4
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        model: win.gridded ? shownApps : null
                        keyNavigationEnabled: true
                        highlightMoveDuration: 0
                        // As many columns as fit, sharing out the spare width.
                        readonly property int columns: Math.max(1, Math.floor(width / 112))
                        cellWidth: Math.floor(width / columns)
                        cellHeight: 108
                        topMargin: 8
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                        delegate: Rectangle {
                            id: tile
                            required property int index
                            required property string appId
                            required property string name
                            required property string comment
                            required property string icon
                            width: grid.cellWidth - 6
                            height: grid.cellHeight - 6
                            radius: 12
                            readonly property bool current: grid.activeFocus && grid.currentIndex === index
                            color: current || tileArea.containsMouse ? look.alpha(look.accent, 0.22) : "transparent"
                            // Icons at the same height in every tile, however many lines the name takes.
                            Column {
                                anchors.top: parent.top
                                anchors.topMargin: 12
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: parent.width - 10
                                spacing: 6
                                StoreIcon { anchors.horizontalCenter: parent.horizontalCenter; icon: tile.icon; size: 48 }
                                Text {
                                    width: parent.width
                                    text: tile.name
                                    color: look.text
                                    horizontalAlignment: Text.AlignHCenter
                                    wrapMode: Text.WordWrap
                                    maximumLineCount: 2
                                    elide: Text.ElideRight
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    font.weight: Font.Medium
                                }
                            }
                            MouseArea {
                                id: tileArea
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                cursorShape: Qt.PointingHandCursor
                                onClicked: (event) => event.button === Qt.RightButton
                                    ? win.appMenu(tile.appId, tile, event.x, event.y) : win.open(tile.appId)
                            }
                            ToolTip.visible: tileArea.containsMouse && tile.comment !== ""
                            ToolTip.delay: 700
                            ToolTip.text: tile.comment
                            Accessible.role: Accessible.Button
                            Accessible.name: tile.name
                        }
                        Keys.onReturnPressed: if (currentIndex >= 0) win.open(shownApps.get(currentIndex).appId)
                        Keys.onUpPressed: currentIndex >= columns ? moveCurrentIndexUp() : search.forceActiveFocus()
                        Keys.onMenuPressed: if (currentItem) win.appMenu(shownApps.get(currentIndex).appId, currentItem, 40, 30)
                    }
                }

                // The same space, for places.
                Flickable {
                    contentHeight: placeList.implicitHeight + 16
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    ColumnLayout {
                        id: placeList
                        x: 12; y: 8
                        width: parent.width - 24
                        spacing: 2
                        Repeater {
                            model: win.places
                            delegate: PanelButton {
                                required property var modelData
                                shell: look
                                Layout.fillWidth: true
                                text: win.tr(modelData[0])
                                iconName: modelData[1]
                                iconSize: 24
                                bold: true
                                onClicked: { launcher.openFolder(modelData[2]); win.close() }
                            }
                        }
                    }
                }
            }

            Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: look.alpha(look.border, 0.8) }
            // Tabs, and the ways to leave, along the bottom.
            RowLayout {
                Layout.fillWidth: true
                Layout.margins: 8
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                spacing: 4
                PanelButton {
                    shell: look
                    text: win.tr("Applications")
                    iconName: "view-app-grid-symbolic"
                    underline: true
                    active: pages.currentIndex === 0
                    onClicked: pages.currentIndex = 0
                }
                PanelButton {
                    shell: look
                    text: win.tr("Places")
                    iconName: "folder-symbolic"
                    underline: true
                    active: pages.currentIndex === 1
                    onClicked: pages.currentIndex = 1
                }
                Item { Layout.fillWidth: true }
                PanelButton {
                    shell: look; text: win.tr("Sleep"); iconName: "weather-clear-night-symbolic"
                    onClicked: win.leave("suspend")
                }
                PanelButton {
                    shell: look; text: win.tr("Restart"); iconName: "system-reboot-symbolic"
                    onClicked: win.leave("restart")
                }
                PanelButton {
                    shell: look; text: win.tr("Shut Down"); iconName: "system-shutdown-symbolic"
                    onClicked: win.leave("shutdown")
                }
                PanelButton {
                    id: session
                    shell: look; text: win.tr("Session"); iconName: "pan-down-symbolic"
                    onClicked: menu.show([
                        { text: win.tr("Lock screen"), icon: "system-lock-screen-symbolic", run: () => win.leave("lock") },
                        { text: win.tr("Log out"), icon: "system-log-out-symbolic", run: () => win.leave("logout") },
                    ], session, 0, 0)
                }
            }
        }
    }

    // The list: the chosen group, or every app whose words hold what was typed.
    ListModel { id: shownApps }
    property string section: ""
    // Groups show icons in rows; All Applications keeps its lettered list.
    readonly property bool gridded: search.text.trim() === "" && section !== "favorites" && section !== "all"
    readonly property bool lettered: search.text.trim() === "" && section === "all"

    function firstAppIndex() {
        for (let i = 0; i < shownApps.count; i++) {
            if (!shownApps.get(i).isHeader)
                return i
        }
        return -1
    }

    function stepList(delta) {
        let idx = list.currentIndex + delta
        while (idx >= 0 && idx < shownApps.count && shownApps.get(idx).isHeader)
            idx += delta
        if (idx < 0) {
            list.currentIndex = -1
            search.forceActiveFocus()
        } else if (idx < shownApps.count) {
            list.currentIndex = idx
            list.positionViewAtIndex(idx, ListView.Contain)
        }
    }

    function choose(which) {
        section = which
        // Picking a group leaves the search.
        if (search.text !== "")
            search.text = ""
        else
            refill()
    }

    function refill() {
        if (launcher.power)
            return
        const query = search.text.trim().toLowerCase()
        let chosen
        if (query !== "")
            chosen = apps.filter(a => a.words.includes(query))
        else if (section === "favorites")
            chosen = apps.filter(a => favorites.includes(a.id))
        else if (section === "all")
            chosen = apps
        else
            chosen = apps.filter(a => a.category === section)
        const withLetters = query === "" && section === "all"
        let prevLetter = ""
        shownApps.clear()
        for (const a of chosen) {
            if (withLetters && a.letter !== prevLetter) {
                prevLetter = a.letter
                shownApps.append({ isHeader: true, appId: "", name: "", comment: "", icon: "", letter: a.letter })
            }
            shownApps.append({ isHeader: false, appId: a.id, name: a.name, comment: a.comment, icon: a.icon, letter: a.letter })
        }
        list.currentIndex = -1
        list.positionViewAtBeginning()
        grid.currentIndex = -1
        grid.positionViewAtBeginning()
    }

    function open(id) {
        launcher.launch(id)
        close()
    }

    function appMenu(id, item, x, y) {
        const pinnedNow = pinned.includes(id)
        const favoriteNow = favorites.includes(id)
        const app = apps.find(a => a.id === id)
        let entries = [
            { text: tr("Open"), icon: "system-run-symbolic", run: () => open(id) },
            ...menu.appShortcuts(id, app ? app.actions : [], () => win.close()),
            { separator: true },
            { text: tr(favoriteNow ? "Remove from Favorites" : "Add to Favorites"),
              icon: favoriteNow ? "non-starred-symbolic" : "starred-symbolic",
              run: () => launcher.favorite(id, !favoriteNow) },
            { text: tr(pinnedNow ? "Unpin from taskbar" : "Pin to taskbar"), icon: "view-pin-symbolic",
              run: () => launcher.pin(id, !pinnedNow) },
            { text: tr("Add to desktop"), icon: "user-desktop-symbolic", run: () => launcher.addToDesktop(id) },
        ]
        if (launcher.gpu >= 0) {
            entries.push({ separator: true })
            entries.push({ text: tr("Open with the dedicated graphics card"), icon: "video-display-symbolic",
                           run: () => { launcher.launchOnGpu(id); close() } })
        }
        menu.show(entries, item, x, y)
    }
        }
    }
}
