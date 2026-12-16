import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// The welcome screen: what ValkyrieOS is, where to get help, set-up steps, the installer on the
// live system. Its own five languages, chosen at the bottom.
Window {
    id: win

    readonly property var words: JSON.parse(welcome.words || "{}")
    readonly property var links: JSON.parse(welcome.links || "{}")
    readonly property bool maximized: visibility === Window.Maximized
    readonly property var projectLinks: [
        { key: "involve", text: words.involved },
        { key: "development", text: words.development },
        { key: "donate", text: words.donate },
    ].filter(l => links[l.key] !== undefined)

    title: "Welcome"
    width: 900
    height: 660
    minimumWidth: Math.min(640, Math.max(1, Screen.width - 24))
    minimumHeight: Math.min(480, Math.max(1, Screen.height - 24))
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    WelcomeModel { id: welcome }

    function fitToScreen() {
        const maxWidth = Math.max(1, Screen.width - 24)
        const maxHeight = Math.max(1, Screen.height - 24)
        if (width > maxWidth) width = maxWidth
        if (height > maxHeight) height = maxHeight
        // Keep the window reachable if a display mode or scale change moves the
        // available logical bounds underneath its previous position.
        const minX = Screen.virtualX + 12
        const minY = Screen.virtualY + 12
        const maxX = Math.max(minX, Screen.virtualX + Screen.width - width - 12)
        const maxY = Math.max(minY, Screen.virtualY + Screen.height - height - 12)
        x = Math.max(minX, Math.min(x, maxX))
        y = Math.max(minY, Math.min(y, maxY))
    }
    Component.onCompleted: fitToScreen()
    // Keep the existing window inside the new logical bounds after a scale or mode change.
    Timer { interval: 500; running: win.visible; repeat: true; onTriggered: win.fitToScreen() }

    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }

    function tell(title, text) {
        message.title = title
        message.text = text
        message.open()
    }

    // A wide button in a column; `external` ones lead to the web.
    component Entry: Rectangle {
        id: entry
        property string text: ""
        property bool external: false
        // The main action: drawn in the accent colour.
        property bool primary: false
        property string tip: ""
        signal clicked()
        Layout.fillWidth: true
        implicitHeight: 40
        radius: 12
        color: primary ? (entryArea.containsMouse ? Qt.lighter(look.accent, 1.1) : look.accent)
            : entryArea.containsMouse ? look.alpha(look.accent, 0.18) : look.alpha(look.raised, 0.7)
        border.width: entry.activeFocus ? 2 : 1
        border.color: entry.activeFocus || entryArea.containsMouse ? look.accent : look.alpha(look.border, 0.9)
        scale: entryArea.pressed ? 0.97 : 1
        Behavior on scale { NumberAnimation { duration: 100 } }
        Behavior on color { ColorAnimation { duration: 120 } }
        Text {
            anchors.centerIn: parent
            width: parent.width - 20
            horizontalAlignment: Text.AlignHCenter
            text: entry.text + (entry.external ? "  ↗" : "")
            color: entry.primary ? look.accentInk : look.text
            font.weight: entry.primary ? Font.DemiBold : Font.Normal
            font.family: "Inter"
            font.pixelSize: Math.round(13 * look.textScale)
            elide: Text.ElideRight
        }
        MouseArea {
            id: entryArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: entry.clicked()
        }
        ToolTip.visible: tip !== "" && entryArea.containsMouse
        ToolTip.text: tip
        ToolTip.delay: 600
        activeFocusOnTab: true
        Keys.onReturnPressed: clicked()
        Keys.onSpacePressed: clicked()
        Accessible.role: external ? Accessible.Link : Accessible.Button
        Accessible.name: text
        Accessible.onPressAction: clicked()
    }

    component Heading: Text {
        color: look.accent
        font.family: "Inter"
        font.pixelSize: Math.round(12 * look.textScale)
        font.weight: Font.Bold
        font.letterSpacing: 0.8
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }

    Rectangle {
        id: frame
        anchors.fill: parent
        radius: win.maximized ? 0 : 18
        color: look.alpha(look.bg, look.windowOpacity)
        border.width: win.maximized ? 0 : (look.contrast ? 2 : 1)
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
        clip: true
        opacity: 0
        Component.onCompleted: opacity = 1
        Behavior on opacity { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 1
            spacing: 0

            WindowBar {
                Layout.fillWidth: true
                shell: look
                window: win
                title: "ValkyrieOS Welcome"
                iconName: "valkyrieos-logo"

                Rectangle {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    width: 30; height: 30
                    radius: 15
                    color: infoArea.containsMouse ? look.alpha(look.accent, 0.16) : "transparent"
                    IconImage {
                        anchors.centerIn: parent
                        name: "help-about-symbolic"
                        width: 16; height: 16
                        sourceSize: Qt.size(16, 16)
                        color: look.text
                    }
                    MouseArea {
                        id: infoArea
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: win.tell("ValkyrieOS", welcome.releaseInfo())
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: "About"
                }
            }

            Flickable {
                id: page
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: width
                contentHeight: content.implicitHeight + 40
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                ColumnLayout {
                    id: content
                    x: Math.max(28, (page.width - width) / 2)
                    y: 12
                    width: Math.min(820, page.width - 56)
                    spacing: 10

                    Text {
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        text: win.words.welcome || ""
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(30 * look.textScale)
                        font.weight: Font.Bold
                        wrapMode: Text.WordWrap
                        Accessible.role: Accessible.Heading
                        Accessible.name: text
                    }
                    Repeater {
                        model: [win.words.thanks || "", win.words.about || ""]
                        delegate: Text {
                            required property string modelData
                            Layout.fillWidth: true
                            text: modelData
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(14 * look.textScale)
                            wrapMode: Text.WordWrap
                            lineHeight: 1.2
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: 12
                        spacing: 14
                        uniformCellSizes: true

                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            spacing: 8
                            Heading { text: win.words.documentation || "" }
                            Entry { text: win.words.readme || ""; onClicked: win.tell(win.words.readme, welcome.readme) }
                            Entry { text: win.words.release || ""; onClicked: win.tell(win.words.release, welcome.releaseInfo()) }
                            Entry {
                                visible: win.links.wiki !== undefined
                                text: win.words.wiki || ""
                                external: true
                                tip: win.links.wiki || ""
                                onClicked: welcome.visit("wiki")
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            spacing: 8
                            Heading { text: win.words.support || "" }
                            Entry {
                                visible: win.links.forum !== undefined
                                text: win.words.forum || ""
                                external: true
                                tip: win.links.forum || ""
                                onClicked: welcome.visit("forum")
                            }
                            Entry { text: win.words.software || ""; onClicked: welcome.launch("store") }
                        }
                        // Only once at least one of its addresses is set.
                        ColumnLayout {
                            visible: win.projectLinks.length > 0
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            spacing: 8
                            Heading { text: win.words.project || "" }
                            Repeater {
                                model: win.projectLinks
                                delegate: Entry {
                                    required property var modelData
                                    text: modelData.text
                                    external: true
                                    tip: win.links[modelData.key]
                                    onClicked: welcome.visit(modelData.key)
                                }
                            }
                        }
                    }

                    Heading { Layout.topMargin: 12; text: win.words.setUp || "" }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 12
                        uniformCellSizes: true
                        Repeater {
                            model: win.words.steps || []
                            delegate: Entry {
                                required property string modelData
                                required property int index
                                text: modelData
                                onClicked: welcome.setUp(index)
                            }
                        }
                    }

                    // Only the live system has anything to install.
                    Heading { visible: welcome.live; Layout.topMargin: 12; text: win.words.installation || "" }
                    Entry {
                        visible: welcome.live
                        Layout.fillWidth: false
                        Layout.preferredWidth: 260
                        Layout.alignment: Qt.AlignHCenter
                        text: win.words.installer || ""
                        primary: true
                        onClicked: welcome.launch("installer")
                    }
                }
            }

            // ---- Language, the project's networks, and whether it opens at log in.
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 60
                color: look.alpha(look.panel, 0.7)
                Rectangle { width: parent.width; height: 1; color: look.alpha(look.border, 0.8) }

                ComboBox {
                    id: language
                    anchors.left: parent.left
                    anchors.leftMargin: 18
                    anchors.verticalCenter: parent.verticalCenter
                    width: 170
                    height: 34
                    model: JSON.parse(welcome.languages || "[]")
                    currentIndex: welcome.chosen
                    onActivated: (index) => welcome.choose(index)
                    font.family: "Inter"
                    font.pixelSize: Math.round(13 * look.textScale)
                    Accessible.name: "Language"
                    background: Rectangle {
                        radius: 10
                        color: look.alpha(look.raised, language.hovered ? 1 : 0.85)
                        border.width: language.activeFocus ? 2 : 1
                        border.color: language.activeFocus ? look.accent : look.border
                    }
                    contentItem: Text {
                        leftPadding: 12
                        text: language.displayText
                        color: look.text
                        font: language.font
                        verticalAlignment: Text.AlignVCenter
                    }
                    indicator: IconImage {
                        x: language.width - width - 10
                        anchors.verticalCenter: parent.verticalCenter
                        name: "pan-down-symbolic"
                        width: 16; height: 16
                        sourceSize: Qt.size(16, 16)
                        color: look.dim
                    }
                    delegate: ItemDelegate {
                        id: option
                        required property string modelData
                        required property int index
                        width: language.width
                        height: 32
                        highlighted: language.highlightedIndex === index
                        contentItem: Text {
                            text: option.modelData
                            color: look.text
                            font.family: language.font.family
                            font.pixelSize: language.font.pixelSize
                            verticalAlignment: Text.AlignVCenter
                        }
                        background: Rectangle { radius: 8; color: option.highlighted ? look.alpha(look.accent, 0.22) : "transparent" }
                    }
                    popup: Popup {
                        y: -implicitHeight - 4
                        width: language.width
                        implicitHeight: contentItem.implicitHeight + 12
                        padding: 6
                        contentItem: ListView {
                            implicitHeight: contentHeight
                            model: language.popup.visible ? language.delegateModel : null
                            interactive: false
                        }
                        background: Rectangle { radius: 12; color: look.panel; border.width: 1; border.color: look.border }
                    }
                }

                // Only networks with an address get a button.
                Row {
                    anchors.centerIn: parent
                    spacing: 8
                    Repeater {
                        model: [
                            { key: "telegram", name: "Telegram", plain: "mail-send-symbolic" },
                            { key: "discord", name: "Discord", plain: "user-available-symbolic" },
                            { key: "reddit", name: "Reddit", plain: "system-users-symbolic" },
                        ].filter(n => win.links[n.key] !== undefined)
                        delegate: Rectangle {
                            id: social
                            required property var modelData
                            width: 36; height: 36
                            radius: 18
                            color: socialArea.containsMouse ? look.alpha(look.accent, 0.2) : look.alpha(look.raised, 0.8)
                            // The network's own icon when the icon theme has it.
                            IconImage {
                                id: brand
                                anchors.centerIn: parent
                                name: social.modelData.key
                                width: 20; height: 20
                                sourceSize: Qt.size(20, 20)
                            }
                            IconImage {
                                anchors.centerIn: parent
                                visible: brand.status !== Image.Ready
                                name: social.modelData.plain
                                width: 18; height: 18
                                sourceSize: Qt.size(18, 18)
                                color: look.text
                            }
                            MouseArea {
                                id: socialArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: welcome.visit(social.modelData.key)
                            }
                            ToolTip.visible: socialArea.containsMouse
                            ToolTip.text: modelData.name
                            Accessible.role: Accessible.Link
                            Accessible.name: modelData.name
                        }
                    }
                }

                Row {
                    anchors.right: parent.right
                    anchors.rightMargin: 18
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 10
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: win.words.atStart || ""
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * look.textScale)
                    }
                    Rectangle {
                        id: atStart
                        anchors.verticalCenter: parent.verticalCenter
                        width: 44; height: 24
                        radius: 12
                        color: welcome.atStart ? look.accent : look.border
                        Behavior on color { ColorAnimation { duration: 120 } }
                        Rectangle {
                            x: welcome.atStart ? parent.width - width - 3 : 3
                            anchors.verticalCenter: parent.verticalCenter
                            width: 18; height: 18
                            radius: 9
                            color: welcome.atStart ? look.accentInk : "#ECEFF4"
                            Behavior on x { NumberAnimation { duration: 120 } }
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: welcome.openAtStart(!welcome.atStart)
                        }
                        activeFocusOnTab: true
                        Keys.onSpacePressed: welcome.openAtStart(!welcome.atStart)
                        Accessible.role: Accessible.CheckBox
                        Accessible.checked: welcome.atStart
                        Accessible.name: win.words.atStart || ""
                    }
                }
            }
        }
    }

    // ---- Read me, release info.
    Popup {
        id: message
        property string title: ""
        property string text: ""
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(560, parent ? parent.width - 80 : 560)
        modal: true
        focus: true
        padding: 24
        Overlay.modal: Rectangle { color: "#66000000" }
        background: Rectangle {
            radius: 18
            color: look.panel
            border.width: look.contrast ? 2 : 1
            border.color: look.alpha(look.accent, 0.35)
        }
        contentItem: ColumnLayout {
            spacing: 14
            Text {
                Layout.fillWidth: true
                text: message.title
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(18 * look.textScale)
                font.weight: Font.Bold
            }
            TextEdit {
                Layout.fillWidth: true
                text: message.text
                readOnly: true
                selectByMouse: true
                color: look.text
                selectionColor: look.alpha(look.accent, 0.45)
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                wrapMode: TextEdit.WordWrap
            }
            StoreButton {
                Layout.alignment: Qt.AlignRight
                shell: look
                primary: true
                text: "OK"
                onClicked: message.close()
            }
        }
    }

    ResizeHandles { window: win }
}
