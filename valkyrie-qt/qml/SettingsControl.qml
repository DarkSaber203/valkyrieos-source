import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// A control on a Settings page, as Rust described it (see `ui::Control`): a switch, a list to
// choose from (with a search box when it is long), a slider, a button, text, a field with a
// button, or a ticking clock. Using it calls `backend.act(control.action, value)`.
Item {
    id: root
    required property var shell
    required property var backend
    required property var control
    // The row's title, for screen readers.
    property string title: ""

    implicitWidth: shown.item ? shown.item.implicitWidth : 0
    implicitHeight: shown.item ? shown.item.implicitHeight : 0

    function act(value) { backend.act(control.action, JSON.stringify(value)) }

    Loader {
        id: shown
        anchors.verticalCenter: parent.verticalCenter
        width: root.width
        sourceComponent: {
            switch (root.control.type) {
            case "toggle": return toggleView
            case "choice": return root.control.search ? searchView : choiceView
            case "slider": return sliderView
            case "button": return buttonView
            case "value": return root.control.select ? copyView : valueView
            case "entry": return entryView
            case "clock": return clockView
            }
            return null
        }
    }

    Component {
        id: toggleView
        // Drawn on at once; the page hears about it and is drawn again if it has to be.
        Rectangle {
            id: knobTrack
            property bool on: root.control.on
            implicitWidth: 44
            implicitHeight: 24
            radius: 12
            opacity: root.control.enabled ? 1 : 0.45
            color: on ? root.shell.accent : root.shell.alpha(root.shell.border, 1)
            border.width: knobTrack.activeFocus ? 2 : 0
            border.color: root.shell.text
            Behavior on color { ColorAnimation { duration: 120 } }
            Rectangle {
                x: knobTrack.on ? parent.width - width - 3 : 3
                anchors.verticalCenter: parent.verticalCenter
                width: 18; height: 18
                radius: 9
                color: knobTrack.on ? root.shell.accentInk : "#ECEFF4"
                Behavior on x { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
            }
            function flip() {
                if (!root.control.enabled)
                    return
                on = !on
                root.act(on)
            }
            MouseArea {
                anchors.fill: parent
                enabled: root.control.enabled
                cursorShape: Qt.PointingHandCursor
                onClicked: knobTrack.flip()
            }
            activeFocusOnTab: true
            Keys.onSpacePressed: flip()
            Accessible.role: Accessible.CheckBox
            Accessible.checkable: true
            Accessible.checked: on
            Accessible.name: root.control.label || root.title
            Accessible.onToggleAction: flip()
            Accessible.onPressAction: flip()
        }
    }

    Component {
        id: choiceView
        ComboBox {
            id: combo
            implicitWidth: Math.min(320, Math.max(180, widest.width + 56))
            implicitHeight: 34
            model: root.control.names
            currentIndex: root.control.selected
            enabled: root.control.enabled
            font.family: "Inter"
            font.pixelSize: Math.round(13 * root.shell.textScale)
            onActivated: (index) => root.act(index)
            Accessible.name: root.title
            TextMetrics {
                id: widest
                font: combo.font
                text: root.control.names.reduce((a, b) => b.length > a.length ? b : a, "")
            }
            background: Rectangle {
                radius: 10
                color: combo.hovered ? root.shell.alpha(root.shell.raised, 1) : root.shell.alpha(root.shell.raised, 0.85)
                border.width: combo.activeFocus ? 2 : 1
                border.color: combo.activeFocus ? root.shell.accent : root.shell.border
                opacity: combo.enabled ? 1 : 0.5
            }
            contentItem: Text {
                leftPadding: 12
                rightPadding: 30
                text: combo.displayText
                color: root.shell.text
                font: combo.font
                verticalAlignment: Text.AlignVCenter
                elide: Text.ElideRight
            }
            indicator: IconImage {
                x: combo.width - width - 10
                anchors.verticalCenter: parent.verticalCenter
                name: "pan-down-symbolic"
                width: 16; height: 16
                sourceSize: Qt.size(16, 16)
                color: root.shell.dim
            }
            delegate: ItemDelegate {
                id: option
                required property var modelData
                required property int index
                width: ListView.view ? ListView.view.width : 200
                height: 32
                highlighted: combo.highlightedIndex === index
                contentItem: Text {
                    text: option.modelData
                    color: root.shell.text
                    font.family: combo.font.family
                    font.pixelSize: combo.font.pixelSize
                    font.weight: option.index === combo.currentIndex ? Font.DemiBold : Font.Normal
                    verticalAlignment: Text.AlignVCenter
                    elide: Text.ElideRight
                }
                background: Rectangle {
                    radius: 8
                    color: option.highlighted ? root.shell.alpha(root.shell.accent, 0.22) : "transparent"
                }
            }
            popup: Popup {
                y: combo.height + 4
                width: Math.max(combo.width, 220)
                implicitHeight: Math.min(contentItem.implicitHeight + 12, 360)
                margins: 8
                padding: 6
                contentItem: ListView {
                    clip: true
                    implicitHeight: contentHeight
                    model: combo.popup.visible ? combo.delegateModel : null
                    currentIndex: combo.highlightedIndex
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar {}
                }
                background: Rectangle {
                    radius: 12
                    color: root.shell.panel
                    border.width: 1
                    border.color: root.shell.border
                }
            }
        }
    }

    Component {
        id: searchView
        // For long lists (time zones, languages, apps): a button that opens a list with a search box.
        StoreButton {
            id: opener
            shell: root.shell
            busy: !root.control.enabled
            implicitWidth: Math.min(320, Math.max(180, current.implicitWidth + 50))
            implicitHeight: 34
            text: ""
            Text {
                id: current
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.right: parent.right
                anchors.rightMargin: 30
                anchors.verticalCenter: parent.verticalCenter
                text: root.control.names[root.control.selected] || ""
                color: root.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
                elide: Text.ElideRight
            }
            IconImage {
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                name: "pan-down-symbolic"
                width: 16; height: 16
                sourceSize: Qt.size(16, 16)
                color: root.shell.dim
            }
            Accessible.name: root.title + ": " + current.text
            onClicked: {
                finder.text = ""
                picker.open()
            }

            Popup {
                id: picker
                y: opener.height + 4
                x: opener.width - width
                width: 340
                height: 380
                // Kept inside the window: it moves up when there is no room below.
                margins: 8
                padding: 8
                focus: true
                onOpened: finder.forceActiveFocus()
                readonly property var matches: {
                    const query = finder.text.trim().toLowerCase()
                    const all = root.control.names.map((name, index) => ({ name: name, index: index }))
                    return query === "" ? all : all.filter(m => m.name.toLowerCase().indexOf(query) >= 0)
                }
                function choose(index) {
                    picker.close()
                    root.act(index)
                }
                background: Rectangle {
                    radius: 12
                    color: root.shell.panel
                    border.width: 1
                    border.color: root.shell.border
                }
                contentItem: ColumnLayout {
                    spacing: 6
                    SettingsField {
                        id: finder
                        Layout.fillWidth: true
                        shell: root.shell
                        placeholderText: root.shell.tr("Search")
                        onAccepted: if (picker.matches.length > 0) picker.choose(picker.matches[0].index)
                        Keys.onDownPressed: found.forceActiveFocus()
                    }
                    ListView {
                        id: found
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        model: picker.matches
                        boundsBehavior: Flickable.StopAtBounds
                        ScrollBar.vertical: ScrollBar {}
                        keyNavigationEnabled: true
                        Component.onCompleted: positionViewAtIndex(root.control.selected, ListView.Center)
                        delegate: Rectangle {
                            id: entry
                            required property var modelData
                            required property int index
                            width: found.width - 10
                            height: 32
                            radius: 8
                            color: entryArea.containsMouse || (found.activeFocus && found.currentIndex === index)
                                ? root.shell.alpha(root.shell.accent, 0.22) : "transparent"
                            Text {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                text: entry.modelData.name
                                color: root.shell.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * root.shell.textScale)
                                font.weight: entry.modelData.index === root.control.selected ? Font.DemiBold : Font.Normal
                                verticalAlignment: Text.AlignVCenter
                                elide: Text.ElideRight
                            }
                            MouseArea {
                                id: entryArea
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: picker.choose(entry.modelData.index)
                            }
                        }
                        Keys.onReturnPressed: if (currentIndex >= 0) picker.choose(picker.matches[currentIndex].index)
                    }
                }
            }
        }
    }

    Component {
        id: sliderView
        // Throttled live drag (~35 ms) with a release commit and no Binding-restore snap-back.
        Slider {
            id: slider
            implicitWidth: 260
            from: root.control.from
            to: root.control.to
            stepSize: 1
            live: true
            enabled: root.control.enabled
            opacity: enabled ? 1 : 0.5
            Accessible.name: root.title
            readonly property real externalValue: root.control.value
            property bool pending: false
            property int lastSent: -1
            property bool dragNotified: false

            Component.onCompleted: slider.value = externalValue
            Component.onDestruction: {
                if (slider.dragNotified && root.backend && root.backend.endDrag)
                    root.backend.endDrag()
            }
            onExternalValueChanged: {
                if (!slider.pressed && !throttle.running && !settle.running)
                    slider.value = externalValue
            }

            function emitValue() {
                const v = Math.round(slider.value)
                if (v !== slider.lastSent) {
                    slider.lastSent = v
                    root.act(v)
                    lookSync.restart()
                }
                slider.pending = false
            }

            onMoved: {
                settle.restart()
                if (!throttle.running) {
                    slider.emitValue()
                    throttle.start()
                } else {
                    slider.pending = true
                }
            }
            onPressedChanged: {
                if (!slider.pressed) {
                    throttle.stop()
                    if (slider.pending || Math.round(slider.value) !== slider.lastSent)
                        slider.emitValue()
                    settle.restart()
                    if (slider.dragNotified && root.backend && root.backend.endDrag) {
                        slider.dragNotified = false
                        root.backend.endDrag()
                    }
                } else {
                    slider.lastSent = -1
                    if (!slider.dragNotified && root.backend && root.backend.beginDrag) {
                        slider.dragNotified = true
                        root.backend.beginDrag()
                    }
                }
            }
            Timer {
                id: throttle
                interval: 35
                onTriggered: {
                    if (slider.pending) {
                        slider.emitValue()
                        if (slider.pressed)
                            throttle.start()
                    }
                }
            }
            Timer {
                id: lookSync
                interval: 60
                onTriggered: if (root.shell && root.shell.reload) root.shell.reload()
            }
            Timer { id: settle; interval: 600 }
            background: Rectangle {
                x: slider.leftPadding
                y: slider.topPadding + slider.availableHeight / 2 - height / 2
                width: slider.availableWidth
                height: 5
                radius: 3
                color: root.shell.border
                Rectangle {
                    width: slider.visualPosition * parent.width
                    height: parent.height
                    radius: 3
                    color: root.shell.accent
                }
            }
            handle: Rectangle {
                x: slider.leftPadding + slider.visualPosition * (slider.availableWidth - width)
                y: slider.topPadding + slider.availableHeight / 2 - height / 2
                width: 16; height: 16
                radius: 8
                color: "#ECEFF4"
                border.width: slider.activeFocus ? 2 : 0
                border.color: root.shell.accent
                scale: slider.pressed ? 1.15 : 1
                Behavior on scale { NumberAnimation { duration: 100 } }
            }
            ToolTip {
                parent: slider.handle
                visible: slider.pressed
                text: Math.round(slider.value)
            }
        }
    }

    Component {
        id: buttonView
        StoreButton {
            shell: root.shell
            text: root.control.text
            primary: root.control.style === "primary"
            danger: root.control.style === "danger"
            busy: !root.control.enabled
            onClicked: root.act(true)
            activeFocusOnTab: root.control.enabled
            Keys.onReturnPressed: root.act(true)
            Keys.onSpacePressed: root.act(true)
            border.width: activeFocus ? 2 : (primary ? 0 : 1)
        }
    }

    Component {
        id: valueView
        Text {
            text: root.control.text
            color: root.shell.dim
            font.family: "Inter"
            font.pixelSize: Math.round(13 * root.shell.textScale)
            horizontalAlignment: Text.AlignRight
            wrapMode: Text.WordWrap
        }
    }

    Component {
        id: copyView
        TextEdit {
            text: root.control.text
            readOnly: true
            selectByMouse: true
            selectionColor: root.shell.alpha(root.shell.accent, 0.45)
            color: root.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(13 * root.shell.textScale)
            horizontalAlignment: TextEdit.AlignRight
            wrapMode: TextEdit.WrapAnywhere
        }
    }

    Component {
        id: entryView
        RowLayout {
            id: entryRow
            spacing: 8
            readonly property bool good: typed.text.trim() !== ""
                && (root.control.pattern === "" || new RegExp(root.control.pattern).test(typed.text.trim()))
            function send() {
                if (good && root.control.button !== "")
                    root.act(typed.text.trim())
            }
            SettingsField {
                id: typed
                Layout.preferredWidth: 280
                Layout.fillWidth: true
                shell: root.shell
                placeholderText: root.control.placeholder
                onAccepted: entryRow.send()
            }
            StoreButton {
                visible: root.control.button !== ""
                shell: root.shell
                text: root.control.button
                busy: !entryRow.good
                onClicked: entryRow.send()
            }
        }
    }

    Component {
        id: clockView
        Text {
            id: clock
            property date now: new Date()
            color: root.shell.text
            font.family: "Inter"
            font.pixelSize: Math.round(14 * root.shell.textScale)
            font.weight: Font.DemiBold
            font.features: { "tnum": 1 }
            horizontalAlignment: Text.AlignRight
            Timer { interval: 1000; running: true; repeat: true; triggeredOnStart: true; onTriggered: clock.now = new Date() }
            // The time in the zone Rust read, whatever zone this program started in.
            text: {
                const t = new Date(clock.now.getTime() + root.control.offset * 1000)
                const two = n => (n < 10 ? "0" : "") + n
                const locale = Qt.locale()
                let hours = t.getUTCHours()
                let suffix = ""
                if (!root.control.h24) {
                    suffix = hours < 12 ? " AM" : " PM"
                    hours = hours % 12 || 12
                }
                return locale.dayName(t.getUTCDay()) + " " + t.getUTCDate() + " " + locale.monthName(t.getUTCMonth())
                    + " " + t.getUTCFullYear() + ", " + (root.control.h24 ? two(hours) : hours) + ":"
                    + two(t.getUTCMinutes()) + ":" + two(t.getUTCSeconds()) + suffix
            }
        }
    }
}
