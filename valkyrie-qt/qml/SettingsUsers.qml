import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Dialogs

// Settings > Users: the accounts on the left, the chosen one (or the form for a new one) on the
// right. Your own picture, name and email go through AccountsService with no password; other
// changes are made by Rust, through sudo or a terminal that asks for the password.
RowLayout {
    id: root
    required property var shell
    required property var info
    signal sent(var value)

    readonly property bool adding: info.selected === ""
    readonly property var person: info.people.find(p => p.name === info.selected) || null
    readonly property var stockAvatars: info.stockAvatars || []

    function urlToLocalPath(u) {
        const s = u.toString()
        if (!s.startsWith("file://"))
            return s
        return decodeURIComponent(s.slice(7))
    }

    FileDialog {
        id: picturePicker
        title: root.shell.tr("Choose a profile picture")
        nameFilters: ["Images (*.png *.jpg *.jpeg *.webp *.bmp)"]
        onAccepted: {
            if (!root.person)
                return
            const path = root.urlToLocalPath(selectedFile)
            if (path)
                root.sent({ setAvatar: { name: root.person.name, path: path } })
        }
    }

    spacing: 16

    component Avatar: AvatarCircle {
        shell: root.shell
    }

    component Label: Text {
        color: root.shell.dim
        font.family: "Inter"
        font.pixelSize: Math.round(12 * root.shell.textScale)
    }

    // A switch like the ones on the other pages, for a form that is sent all at once.
    component Check: Rectangle {
        id: check
        property bool on: false
        property string label: ""
        implicitWidth: 44
        implicitHeight: 24
        radius: 12
        opacity: enabled ? 1 : 0.45
        color: on ? root.shell.accent : root.shell.border
        Rectangle {
            x: check.on ? parent.width - width - 3 : 3
            anchors.verticalCenter: parent.verticalCenter
            width: 18; height: 18
            radius: 9
            color: check.on ? root.shell.accentInk : "#ECEFF4"
            Behavior on x { NumberAnimation { duration: 120 } }
        }
        MouseArea { anchors.fill: parent; onClicked: check.on = !check.on }
        activeFocusOnTab: true
        Keys.onSpacePressed: on = !on
        Accessible.role: Accessible.CheckBox
        Accessible.checked: on
        Accessible.name: label
    }

    // ---- The accounts
    Rectangle {
        Layout.preferredWidth: 250
        Layout.alignment: Qt.AlignTop
        implicitHeight: list.implicitHeight + 12
        radius: 14
        color: root.shell.alpha(root.shell.raised, 0.55)
        Column {
            id: list
            x: 6; y: 6
            width: parent.width - 12
            spacing: 2
            Repeater {
                model: root.info.people
                delegate: Rectangle {
                    id: account
                    required property var modelData
                    readonly property bool current: modelData.name === root.info.selected
                    width: list.width
                    height: 54
                    radius: 10
                    color: current ? root.shell.alpha(root.shell.accent, 0.22) : accountArea.containsMouse ? root.shell.alpha(root.shell.raised, 0.9) : "transparent"
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 8
                        spacing: 10
                        Avatar {
                            letters: account.modelData.initials
                            avatarUrl: account.modelData.avatar || ""
                        }
                        Column {
                            Layout.fillWidth: true
                            Text {
                                width: parent.width
                                text: account.modelData.full || account.modelData.name
                                color: root.shell.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * root.shell.textScale)
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }
                            Label {
                                width: parent.width
                                text: account.modelData.mine ? root.shell.tr("You")
                                    : account.modelData.admin ? root.shell.tr("Administrator") : root.shell.tr("Standard")
                                elide: Text.ElideRight
                            }
                        }
                    }
                    MouseArea {
                        id: accountArea
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: root.sent({ select: account.modelData.name })
                    }
                    Accessible.role: Accessible.ListItem
                    Accessible.name: modelData.full || modelData.name
                }
            }
            StoreButton {
                width: list.width
                shell: root.shell
                primary: root.adding
                text: root.shell.tr("Add an account")
                onClicked: root.sent({ select: "" })
            }
        }
    }

    // ---- The chosen account
    Rectangle {
        Layout.fillWidth: true
        Layout.alignment: Qt.AlignTop
        implicitHeight: form.implicitHeight + 36
        radius: 14
        color: root.shell.alpha(root.shell.raised, 0.55)

        ColumnLayout {
            id: form
            x: 18; y: 18
            width: parent.width - 36
            spacing: 10

            // A new account.
            ColumnLayout {
                visible: root.adding
                Layout.fillWidth: true
                spacing: 8
                Text {
                    text: root.shell.tr("New account")
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(18 * root.shell.textScale)
                    font.weight: Font.Bold
                }
                Label { text: root.shell.tr("Full name") }
                SettingsField { id: newFull; Layout.fillWidth: true; shell: root.shell; placeholderText: root.shell.tr("Full name") }
                Label { text: root.shell.tr("Account name (lower case, no spaces)") }
                SettingsField {
                    id: newName
                    Layout.fillWidth: true
                    shell: root.shell
                    placeholderText: root.shell.tr("Account name")
                    validator: RegularExpressionValidator { regularExpression: /[a-z][a-z0-9_-]{0,31}/ }
                    // Suggest one from the full name until the person types their own.
                    property bool own: false
                    onTextEdited: own = text !== ""
                }
                Connections {
                    target: newFull
                    function onTextEdited() {
                        if (!newName.own)
                            newName.text = newFull.text.toLowerCase().split(/\s+/)[0].normalize("NFD").replace(/[^a-z0-9_-]/g, "").slice(0, 32)
                    }
                }
                RowLayout {
                    spacing: 10
                    Check { id: newAdmin; label: root.shell.tr("Administrator") }
                    Text {
                        text: root.shell.tr("Administrator (can install apps and change the system)")
                        color: root.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * root.shell.textScale)
                    }
                }
                StoreButton {
                    shell: root.shell
                    primary: true
                    busy: !/^[a-z][a-z0-9_-]{0,31}$/.test(newName.text) || /[:,]/.test(newFull.text)
                    text: root.shell.tr("Create account…")
                    onClicked: root.sent({ create: { name: newName.text, full: newFull.text, admin: newAdmin.on } })
                }
                Label {
                    Layout.fillWidth: true
                    text: root.shell.tr("A terminal opens to ask for your password, then the new account's.")
                    wrapMode: Text.WordWrap
                }
            }

            // An account that exists.
            ColumnLayout {
                visible: root.person !== null
                Layout.fillWidth: true
                spacing: 8
                RowLayout {
                    spacing: 14
                    Avatar {
                        letters: root.person ? root.person.initials : ""
                        avatarUrl: root.person && root.person.avatar ? root.person.avatar : ""
                        size: 64
                        ringWidth: 2
                    }
                    Column {
                        Text {
                            text: root.person ? (root.person.full || root.person.name) : ""
                            color: root.shell.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(18 * root.shell.textScale)
                            font.weight: Font.Bold
                        }
                        Label { text: root.person ? root.person.name + " · " + root.person.home : "" }
                    }
                }
                Label {
                    text: root.shell.tr("Profile picture")
                    Layout.topMargin: 4
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: 8
                    visible: root.stockAvatars.length > 0
                    Repeater {
                        model: root.stockAvatars
                        delegate: Item {
                            id: stockTile
                            required property var modelData
                            width: 44
                            height: 44
                            AvatarCircle {
                                anchors.fill: parent
                                shell: root.shell
                                size: 44
                                avatarUrl: stockTile.modelData.url
                                letters: stockTile.modelData.name.charAt(0)
                                highlight: stockArea.containsMouse
                            }
                            MouseArea {
                                id: stockArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (root.person)
                                        root.sent({ setAvatar: { name: root.person.name, path: stockTile.modelData.path } })
                                }
                            }
                            ToolTip.visible: stockArea.containsMouse
                            ToolTip.delay: 400
                            ToolTip.text: stockTile.modelData.name
                        }
                    }
                }
                RowLayout {
                    spacing: 8
                    StoreButton {
                        shell: root.shell
                        text: root.shell.tr("Choose picture…")
                        onClicked: picturePicker.open()
                    }
                    StoreButton {
                        visible: root.person !== null && !!root.person.avatar
                        shell: root.shell
                        text: root.shell.tr("Remove picture")
                        onClicked: root.sent({ clearAvatar: root.person.name })
                    }
                }
                Label { text: root.shell.tr("Full name") }
                SettingsField {
                    id: fullName
                    Layout.fillWidth: true
                    shell: root.shell
                    text: root.person ? root.person.full : ""
                }
                Label { text: root.shell.tr("Email") }
                SettingsField {
                    id: email
                    Layout.fillWidth: true
                    shell: root.shell
                    // Only your own: AccountsService lets you change it with no password.
                    enabled: root.person ? root.person.mine : false
                    placeholderText: root.person && root.person.mine ? "name@example.org" : ""
                    text: root.person ? (root.person.email || "") : ""
                    readonly property bool good: text === "" || /^[^\s@]+@[^\s@.][^\s@]*\.[^\s@]*[^\s@.]$/.test(text)
                }
                RowLayout {
                    spacing: 10
                    Check {
                        id: admin
                        label: root.shell.tr("Administrator")
                        on: root.person ? root.person.admin : false
                        // Taking administration away from yourself could lock you out of everything.
                        enabled: root.person ? !root.person.mine : false
                    }
                    Text {
                        Layout.fillWidth: true
                        text: root.shell.tr("Administrator (can install apps and change the system)")
                        color: root.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * root.shell.textScale)
                        wrapMode: Text.WordWrap
                    }
                }
                RowLayout {
                    spacing: 8
                    readonly property bool changed: root.person !== null
                        && (fullName.text !== root.person.full || admin.on !== root.person.admin
                            || (root.person.mine && email.text !== (root.person.email || "")))
                    StoreButton {
                        shell: root.shell
                        primary: true
                        busy: !parent.changed || /[:,]/.test(fullName.text) || !email.good
                        text: root.shell.tr("Apply")
                        onClicked: root.sent({ apply: root.person.mine
                            ? { name: root.person.name, full: fullName.text, email: email.text }
                            : { name: root.person.name, full: fullName.text, admin: admin.on } })
                    }
                    StoreButton {
                        shell: root.shell
                        busy: !parent.changed
                        text: root.shell.tr("Reset")
                        onClicked: root.sent({ select: root.person.name })
                    }
                }
                Rectangle { Layout.fillWidth: true; Layout.topMargin: 6; Layout.bottomMargin: 6; implicitHeight: 1; color: root.shell.border }
                Flow {
                    Layout.fillWidth: true
                    spacing: 8
                    StoreButton {
                        shell: root.shell
                        text: root.shell.tr("Change password…")
                        onClicked: root.sent({ password: root.person.name })
                    }
                    StoreButton {
                        visible: root.info.fingerprint && root.person !== null && root.person.mine
                        shell: root.shell
                        text: root.shell.tr("Fingerprint…")
                        onClicked: root.sent({ fingerprint: true })
                    }
                    StoreButton {
                        visible: root.person !== null && !root.person.mine
                        shell: root.shell
                        danger: true
                        text: root.shell.tr("Remove account…")
                        onClicked: root.sent({ delete: root.person.name })
                    }
                }
            }
        }
    }
}
