import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import Valkyrie

Popup {
    id: root
    required property var shell
    property bool transfersRunning: false
    property var pendingPaths: []
    property string mode: "list"
    property string selectedId: ""
    property string selectedName: ""
    readonly property var entries: JSON.parse(vaults.entries || "[]")
    readonly property bool working: vaults.busy
    signal openFolder(string path)
    signal moveFiles(var paths, string destination)
    signal vaultsChanged()

    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(600, parent ? parent.width - 32 : 600)
    height: Math.min(body.implicitHeight + 44, parent ? parent.height - 40 : 600)
    padding: 22
    modal: true
    focus: true
    closePolicy: vaults.busy ? Popup.NoAutoClose : Popup.CloseOnEscape | Popup.CloseOnPressOutside
    Overlay.modal: Rectangle { color: "#66000000" }
    background: Rectangle {
        radius: 18
        color: root.shell.panel
        border.color: root.shell.alpha(root.shell.accent, 0.35)
    }

    function show(paths) {
        pendingPaths = paths || []
        mode = "list"
        clearSecrets()
        vaults.error = ""
        vaults.notice = ""
        vaults.refresh()
        open()
    }
    function clearSecrets() { password.text = ""; confirmation.text = "" }
    function submit() {
        if (vaults.busy) return
        if (mode === "create") {
            if (vaultName.text.trim() === "" || password.text.length < 12 || password.text !== confirmation.text) return
            vaults.create(vaultName.text, password.text)
        } else if (mode === "unlock") {
            if (password.text === "") return
            vaults.unlock(selectedId, password.text)
        }
        clearSecrets()
    }
    function choose(entry) {
        vaults.error = ""
        if (entry.unlocked) vaults.open(entry.id)
        else {
            selectedId = entry.id
            selectedName = entry.name
            mode = "unlock"
            clearSecrets()
            password.forceActiveFocus()
        }
    }
    onClosed: { clearSecrets(); pendingPaths = [] }

    VaultModel {
        id: vaults
        onCreated: root.mode = "list"
        onChanged: root.vaultsChanged()
        onOpened: path => {
            const paths = root.pendingPaths
            root.close()
            if (paths.length) root.moveFiles(paths, path)
            else root.openFolder(path)
        }
    }
    Timer { interval: 3000; repeat: true; running: true; onTriggered: vaults.refresh() }

    component VaultButton: StoreButton {
        activeFocusOnTab: true
        opacity: enabled ? 1 : 0.45
        border.width: activeFocus ? 2 : (primary ? 0 : 1)
        border.color: activeFocus ? root.shell.accent : root.shell.border
        Keys.onReturnPressed: if (enabled && !busy) clicked()
        Keys.onSpacePressed: if (enabled && !busy) clicked()
    }

    component Words: Text {
        Layout.fillWidth: true
        color: root.shell.text
        font.family: "Inter"
        font.pixelSize: Math.round(13 * root.shell.textScale)
        wrapMode: Text.WordWrap
    }
    contentItem: ScrollView {
        clip: true
        contentWidth: availableWidth
        ColumnLayout {
            id: body
            width: parent.width
            spacing: 14
            Words {
                text: root.mode === "create" ? root.shell.tr("Create encrypted vault")
                    : root.mode === "unlock" ? root.shell.tr("Unlock vault") + " · " + root.selectedName
                    : root.pendingPaths.length ? root.shell.tr("Move to vault…") : root.shell.tr("Vaults")
                font.pixelSize: Math.round(20 * root.shell.textScale)
                font.weight: Font.Bold
            }
            Words {
                visible: root.mode === "list"
                text: root.shell.tr("Keep files and folders encrypted behind a passphrase. Unlock a vault to use its contents, then lock it when finished. Closing Files does not lock open vaults.")
            }
            Words {
                visible: root.pendingPaths.length > 0
                text: root.shell.tr("The selected items will be moved after you choose an unlocked vault. Existing backups, snapshots and old previews are not erased by moving files.")
                color: root.shell.dim
            }
            Words {
                visible: root.mode === "list" && !root.entries.length
                text: root.shell.tr("No vaults yet. Create one to get started.")
                color: root.shell.dim
            }
            Repeater {
                model: root.mode === "list" ? root.entries : []
                delegate: Rectangle {
                    id: vaultRow
                    required property var modelData
                    Layout.fillWidth: true
                    implicitHeight: rowContent.implicitHeight + 24
                    radius: 12
                    color: root.shell.alpha(root.shell.raised, 0.7)
                    ColumnLayout {
                        id: rowContent
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 6
                        Words { text: vaultRow.modelData.name; font.weight: Font.DemiBold }
                        Words {
                            text: vaultRow.modelData.unlocked ? root.shell.tr("Unlocked")
                                : vaultRow.modelData.initialized ? root.shell.tr("Locked") : root.shell.tr("Setup incomplete — unlock to retry")
                            color: vaultRow.modelData.unlocked ? root.shell.accent : root.shell.dim
                        }
                        Words {
                            text: root.shell.tr("Encrypted storage:") + " " + vaultRow.modelData.cipher
                            color: root.shell.dim
                            font.pixelSize: Math.round(11 * root.shell.textScale)
                            wrapMode: Text.WrapAnywhere
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            Item { Layout.fillWidth: true }
                            VaultButton {
                                shell: root.shell
                                text: root.shell.tr("Lock")
                                visible: vaultRow.modelData.unlocked
                                enabled: !vaults.busy && !root.transfersRunning
                                onClicked: vaults.lock(vaultRow.modelData.id)
                            }
                            VaultButton {
                                shell: root.shell
                                text: vaultRow.modelData.unlocked
                                    ? (root.pendingPaths.length ? root.shell.tr("Move here") : root.shell.tr("Open"))
                                    : root.shell.tr("Unlock…")
                                primary: true
                                enabled: !vaults.busy
                                onClicked: root.choose(vaultRow.modelData)
                            }
                        }
                    }
                }
            }
            Words {
                visible: root.mode === "create"
                text: root.shell.tr("Choose a passphrase of at least 12 characters. If you forget it, ValkyrieOS cannot recover your files. Back up the entire encrypted storage folder, including gocryptfs.conf.")
            }
            SettingsField {
                id: vaultName
                shell: root.shell
                Layout.fillWidth: true
                visible: root.mode === "create"
                enabled: !vaults.busy
                maximumLength: 60
                placeholderText: root.shell.tr("Vault name")
                Accessible.name: root.shell.tr("Vault name")
                onAccepted: password.forceActiveFocus()
            }
            SettingsField {
                id: password
                shell: root.shell
                Layout.fillWidth: true
                visible: root.mode !== "list"
                enabled: !vaults.busy
                echoMode: TextInput.Password
                inputMethodHints: Qt.ImhHiddenText | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                maximumLength: 1024
                placeholderText: root.shell.tr("Passphrase")
                Accessible.name: root.shell.tr("Passphrase")
                onAccepted: root.mode === "create" ? confirmation.forceActiveFocus() : root.submit()
            }
            SettingsField {
                id: confirmation
                shell: root.shell
                Layout.fillWidth: true
                visible: root.mode === "create"
                enabled: !vaults.busy
                echoMode: TextInput.Password
                inputMethodHints: Qt.ImhHiddenText | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                maximumLength: 1024
                placeholderText: root.shell.tr("Confirm passphrase")
                Accessible.name: root.shell.tr("Confirm passphrase")
                onAccepted: root.submit()
            }
            Words {
                visible: root.mode === "create" && confirmation.text !== "" && password.text !== confirmation.text
                text: root.shell.tr("The passphrases do not match.")
                color: "#BF616A"
            }
            Words {
                visible: root.mode === "list" && root.transfersRunning
                text: root.shell.tr("Finish or cancel file transfers before locking a vault.")
                color: root.shell.dim
            }
            Words {
                visible: root.mode === "list"
                text: root.shell.tr("Files keeps vault previews and recent-file entries out of its saved data. Apps you open from a vault may save their own copies or history. Vaults protect files while locked.")
                color: root.shell.dim
            }
            Words { text: vaults.error; visible: text !== ""; color: "#BF616A" }
            Words { text: vaults.notice; visible: text !== ""; color: root.shell.accent }
            Words { text: root.shell.tr("Working…"); visible: vaults.busy; color: root.shell.dim }
            RowLayout {
                Layout.fillWidth: true
                VaultButton {
                    shell: root.shell
                    text: root.mode === "list" ? root.shell.tr("Close") : root.shell.tr("Back")
                    enabled: !vaults.busy
                    onClicked: {
                        if (root.mode === "list") root.close()
                        else { root.mode = "list"; root.clearSecrets(); vaults.error = "" }
                    }
                }
                Item { Layout.fillWidth: true }
                VaultButton {
                    shell: root.shell
                    text: root.mode === "list" ? root.shell.tr("New vault…")
                        : root.mode === "create" ? root.shell.tr("Create vault") : root.shell.tr("Unlock")
                    primary: true
                    enabled: !vaults.busy && (root.mode === "list" || (password.text !== ""
                        && (root.mode !== "create" || (vaultName.text.trim() !== "" && password.text.length >= 12 && password.text === confirmation.text))))
                    onClicked: {
                        if (root.mode === "list") {
                            root.mode = "create"
                            root.clearSecrets()
                            vaultName.text = ""
                            vaults.error = ""
                            vaults.notice = ""
                            vaultName.forceActiveFocus()
                        } else root.submit()
                    }
                }
            }
        }
    }
}
