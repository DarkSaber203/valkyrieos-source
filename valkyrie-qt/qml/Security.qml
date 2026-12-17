import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Valkyrie

// The security setup, one step at a time, and the summary it ends with. Which step it is comes
// from `SecurityModel`; every one can be left for later, and is picked up again from where the
// computer really is, not from where this window thinks it was.
Window {
    id: win

    readonly property string step: pageOverride !== "" ? pageOverride : guard.step
    // "bind-tpm" or "new-key", opened from the summary.
    property string pageOverride: ""
    readonly property var facts: JSON.parse(guard.state || "{}")
    readonly property var lines: JSON.parse(guard.summary || "[]")
    readonly property bool maximized: visibility === Window.Maximized

    title: look.tr("Security")
    width: 820
    height: 680
    minimumWidth: Math.min(600, Math.max(1, Screen.width - 24))
    minimumHeight: Math.min(460, Math.max(1, Screen.height - 24))
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    SecurityModel {
        id: guard
        onFinished: (action) => {
            secret.text = ""
            win.pageOverride = ""
            win.contentItem.Accessible.announce(win.heading)
        }
        onStepChanged: page.contentY = 0
    }
    Component.onCompleted: {
        width = Math.min(width, Math.max(1, Screen.width - 24))
        height = Math.min(height, Math.max(1, Screen.height - 24))
    }
    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }

    function sized(px) { return Math.round(px * look.textScale) }

    readonly property bool needsOneTime: step === "request-key"
    readonly property bool needsPassphrase: step === "bind-tpm" || (step === "new-key" && keySaved.checked && keyRight)
    readonly property bool windowsWarning: facts.windows === true && (step === "enroll-keys" || step === "turn-on-secure-boot")
    readonly property var groups: guard.newKey.split("-")
    readonly property bool keyRight: groups.length === 8
        && partA.text.trim().toLowerCase() === groups[2] && partB.text.trim().toLowerCase() === groups[5]

    readonly property string heading: guard.live ? look.tr("Nothing to set up here")
        : step === "not-managed" ? look.tr("Sign this computer's boot files")
        : step === "enroll-keys" ? look.tr("Put your keys into the firmware")
        : step === "request-key" ? (guard.skipped ? look.tr("The blue screen was skipped") : look.tr("Let this computer trust your system"))
        : step === "confirm-key" ? look.tr("Restart, and say yes on the blue screen")
        : step === "turn-on-secure-boot" ? look.tr("Turn on Secure Boot")
        : step === "restart-signed" ? look.tr("Restart once more")
        : step === "bind-tpm" ? (facts.tpm_missed ? look.tr("The disk asked for your passphrase") : look.tr("Unlock the disk automatically?"))
        : step === "test-tpm" ? (guard.testFailed ? look.tr("The disk did not unlock by itself") : look.tr("Test automatic unlocking"))
        : step === "new-key" ? look.tr("Save your new recovery key")
        : look.tr("How this computer is protected")

    readonly property var paragraphs: guard.live ? [look.tr("This is the live system. Install ValkyrieOS first; the installer asks how the disk should be protected, and this page helps with the rest.")]
        : step === "not-managed" ? [
            look.tr("Secure Boot lets a computer start only software signed with a key it trusts, so nobody can slip in a changed boot loader. For that, ValkyrieOS has to sign what it starts with."),
            look.tr("This makes a key that stays on this computer, puts the kernel and everything it starts with into one signed file, and signs it again after every update. The present boot files stay until the new one has worked once.")]
        : step === "enroll-keys" ? [
            look.tr("The firmware is in Setup Mode: it has no keys and takes new ones. This puts in this computer's own key, together with Microsoft's, which graphics cards and Windows need."),
            look.tr("If it fails, the computer still starts as it does now.")]
        : step === "request-key" ? [
            guard.skipped ? look.tr("Nothing is broken. The computer still does not trust this system's key, so here is another go.")
                : look.tr("Secure Boot lets a computer start only software signed with a key it trusts. Yours does not know this system's key yet."),
            look.tr("Choose a one-time password. At the next restart a blue screen asks for it, to make sure it is really you. Afterwards you can forget it.")]
        : step === "confirm-key" ? [
            look.tr("This confirmation is what makes Secure Boot secure — even we can't skip it for you."),
            look.tr("The blue screen waits 10 seconds for a key press. If you miss it, the system starts as usual and you can try again.")]
        : step === "turn-on-secure-boot" ? [
            look.tr("Your computer now trusts this system. The last thing missing is the check itself, which only you can turn on, in the firmware settings (often called BIOS or UEFI).")]
        : step === "restart-signed" ? [
            look.tr("Secure Boot is on, but this time the computer was started through another boot entry. Restart and pick ValkyrieOS, so the signed files are the ones in use.")]
        : step === "bind-tpm" && facts.tpm_missed ? [
            look.tr("It used to unlock by itself. After a firmware update or a change to Secure Boot, the TPM holds its key back on purpose: it cannot tell your change from someone else's."),
            look.tr("If you did not update or change anything, find out why before going on. Otherwise set it up again below.")]
        : step === "bind-tpm" ? [
            look.tr("The TPM is a small security chip. It can keep a key to your disk and hand it over only while Secure Boot is on and unchanged."),
            look.tr("What it protects against: someone taking the drive out, or starting the computer with other software."),
            look.tr("What it does not: anyone who can power on this computer gets to the sign-in screen without your passphrase. If it might be stolen whole, keep typing the passphrase.")]
        : step === "test-tpm" ? (guard.testFailed ? [
            look.tr("You were asked for the passphrase, which is the safe way for this to fail. It happens when the firmware settings or Secure Boot changed since."),
            look.tr("Set it up again with the button below, or go back to typing the passphrase.")] : [
            look.tr("Restart now to test automatic unlock — your passphrase still works if anything goes wrong.")])
        : step === "new-key" ? [
            look.tr("This opens the disk if you forget the passphrase, or if the computer's parts change. Photograph it or write it down, dashes included, and keep it away from this computer.")]
        : []

    component Body: Text {
        Layout.fillWidth: true
        color: look.text
        font.family: "Inter"
        font.pixelSize: win.sized(14)
        wrapMode: Text.WordWrap
        lineHeight: 1.3
        textFormat: Text.PlainText
    }
    component Dim: Body { color: look.dim; font.pixelSize: win.sized(13) }

    component Field: TextField {
        id: field
        Layout.fillWidth: true
        Layout.maximumWidth: 420
        implicitHeight: 40
        leftPadding: 14
        rightPadding: 14
        color: look.text
        placeholderTextColor: look.dim
        font.family: "Inter"
        font.pixelSize: win.sized(14)
        selectByMouse: true
        enabled: !guard.busy
        background: Rectangle {
            radius: 12
            color: look.alpha(look.raised, 0.8)
            border.width: field.activeFocus ? 2 : 1
            border.color: field.activeFocus ? look.accent : look.border
        }
    }

    component Tick: CheckBox {
        id: tick
        Layout.fillWidth: true
        font.family: "Inter"
        font.pixelSize: win.sized(14)
        enabled: !guard.busy
        indicator: Rectangle {
            y: (tick.height - height) / 2
            width: 20; height: 20
            radius: 6
            color: tick.checked ? look.accent : look.alpha(look.raised, 0.8)
            border.width: tick.activeFocus ? 2 : 1
            border.color: tick.activeFocus || tick.checked ? look.accent : look.dim
            Text {
                anchors.centerIn: parent
                visible: tick.checked
                text: "✓"
                color: look.accentInk
                font.pixelSize: 13
                font.weight: Font.Bold
            }
        }
        contentItem: Text {
            leftPadding: 30
            text: tick.text
            color: look.text
            font: tick.font
            wrapMode: Text.WordWrap
            verticalAlignment: Text.AlignVCenter
        }
    }

    // What MokManager shows, so nobody meets it unprepared.
    component BlueScreen: ColumnLayout {
        id: blue
        property string caption: ""
        property var options: []
        property int pick: 0
        Layout.fillWidth: true
        Layout.alignment: Qt.AlignTop
        spacing: 6
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 104
            radius: 8
            color: "#0000A8"
            border.width: 1
            border.color: look.border
            Column {
                anchors.centerIn: parent
                width: parent.width - 12
                Repeater {
                    model: blue.options
                    delegate: Rectangle {
                        required property string modelData
                        required property int index
                        width: parent.width
                        height: option.implicitHeight + 4
                        color: index === blue.pick ? "#000000" : "transparent"
                        Text {
                            id: option
                            anchors.centerIn: parent
                            width: parent.width
                            horizontalAlignment: Text.AlignHCenter
                            text: modelData
                            color: "#FFFFFF"
                            font.family: "monospace"
                            font.pixelSize: 11
                            wrapMode: Text.WordWrap
                        }
                    }
                }
            }
        }
        Dim { text: blue.caption; horizontalAlignment: Text.AlignHCenter }
        Accessible.role: Accessible.StaticText
        Accessible.name: caption
    }

    Rectangle {
        anchors.fill: parent
        radius: win.maximized ? 0 : 18
        // Nothing may shine through instructions like these.
        color: look.bg
        border.width: win.maximized ? 0 : (look.contrast ? 2 : 1)
        border.color: look.contrast ? look.text : look.alpha(look.accent, 0.30)
        clip: true

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 1
            spacing: 0

            WindowBar {
                Layout.fillWidth: true
                shell: look
                window: win
                title: look.tr("Security")
                iconName: "security-high"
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
                    x: Math.max(32, (page.width - width) / 2)
                    y: 14
                    width: Math.min(680, page.width - 64)
                    spacing: 14

                    // How far along: a real order, each rests on the one before.
                    RowLayout {
                        visible: !guard.live && win.step !== "done" && win.step !== "new-key"
                        Layout.fillWidth: true
                        spacing: 8
                        Repeater {
                            model: [
                                { text: look.tr("Disk encrypted"), ok: win.facts.encrypted === true, show: win.facts.encrypted === true },
                                { text: look.tr("Key trusted"), ok: win.facts.key_trusted === true, show: true },
                                { text: look.tr("Secure Boot on"), ok: win.facts.secure_boot === "on", show: true },
                                { text: look.tr("Automatic unlocking"), ok: win.facts.tpm_worked === true && !win.facts.tpm_missed,
                                  show: win.facts.choice === "tpm" || win.step === "bind-tpm" },
                            ].filter(s => s.show)
                            delegate: Rectangle {
                                required property var modelData
                                Layout.fillWidth: true
                                implicitHeight: 30
                                radius: 15
                                color: modelData.ok ? look.alpha(look.positive, 0.18) : look.alpha(look.raised, 0.6)
                                border.width: 1
                                border.color: modelData.ok ? look.alpha(look.positive, 0.7) : look.border
                                Text {
                                    anchors.centerIn: parent
                                    width: parent.width - 16
                                    horizontalAlignment: Text.AlignHCenter
                                    elide: Text.ElideRight
                                    text: (modelData.ok ? "✓  " : "") + modelData.text
                                    color: modelData.ok ? look.text : look.dim
                                    font.family: "Inter"
                                    font.pixelSize: win.sized(12)
                                }
                                Accessible.role: Accessible.StaticText
                                Accessible.name: modelData.text + ", " + (modelData.ok ? look.tr("done") : look.tr("not yet"))
                            }
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        Layout.topMargin: 4
                        text: win.heading
                        color: look.text
                        font.family: "Inter"
                        font.pixelSize: win.sized(25)
                        font.weight: Font.Bold
                        wrapMode: Text.WordWrap
                        Accessible.role: Accessible.Heading
                        Accessible.name: text
                    }

                    Repeater {
                        model: win.paragraphs
                        delegate: Body { required property string modelData; text: modelData }
                    }

                    // ---- Turning Secure Boot on
                    ColumnLayout {
                        visible: win.step === "turn-on-secure-boot"
                        Layout.fillWidth: true
                        spacing: 8
                        Repeater {
                            model: [
                                look.tr("1.  Restart into the firmware settings with the button below. If that does not open them, press %1 while the computer starts.").arg(guard.firmwareKeys),
                                look.tr("2.  Find Secure Boot, usually under Security, Boot or Authentication, and set it to Enabled. If it asks for a mode, pick Standard or Windows."),
                                look.tr("3.  Save and leave, often with F10."),
                            ]
                            delegate: Body { required property string modelData; text: modelData }
                        }
                        Dim { text: look.tr("If the computer then refuses to start ValkyrieOS, turn Secure Boot off again in the same place. Nothing is lost.") }
                        Dim { text: look.tr("For those who want only keys of their own in the firmware: clear the Secure Boot keys there instead (\"Setup Mode\"), start ValkyrieOS, and this page puts in the new ones.") }
                    }
                    Rectangle {
                        visible: win.step === "turn-on-secure-boot" && win.facts.shim_refused === true
                        Layout.fillWidth: true
                        implicitHeight: refusedText.implicitHeight + 24
                        radius: 12
                        color: look.alpha("#EBCB8B", 0.12)
                        border.width: 1
                        border.color: look.alpha("#EBCB8B", 0.7)
                        Body {
                            id: refusedText
                            x: 14; y: 12
                            width: parent.width - 28
                            text: look.tr("This computer only accepts Windows as it is set now. In the firmware settings, also turn on \"Allow Microsoft 3rd party UEFI CA\" (the name differs a little), or it will refuse to start ValkyrieOS.")
                        }
                    }

                    // ---- Windows on the same computer
                    Rectangle {
                        visible: win.windowsWarning
                        Layout.fillWidth: true
                        implicitHeight: windowsColumn.implicitHeight + 24
                        radius: 12
                        color: look.alpha("#EBCB8B", 0.12)
                        border.width: 1
                        border.color: look.alpha("#EBCB8B", 0.7)
                        ColumnLayout {
                            id: windowsColumn
                            x: 14; y: 12
                            width: parent.width - 28
                            spacing: 8
                            Body { text: look.tr("Windows is on this computer too, and it will still start. But if it uses BitLocker or Device Encryption, it will ask for its own recovery key once after this change. Look that key up first, at account.microsoft.com/devices/recoverykey") }
                            Tick { id: windowsReady; text: look.tr("I have the Windows recovery key, or Windows is not encrypted") }
                        }
                    }

                    // ---- The blue screen
                    GridLayout {
                        visible: !guard.live && (win.step === "confirm-key" || win.step === "request-key")
                        Layout.fillWidth: true
                        columns: content.width > 560 ? 4 : 2
                        columnSpacing: 10
                        rowSpacing: 10
                        uniformCellWidths: true
                        BlueScreen { caption: look.tr("1. Press any key within 10 seconds"); options: ["Press any key to perform MOK management"]; pick: -1 }
                        BlueScreen { caption: look.tr("2. Pick Enroll MOK"); options: ["Continue boot", "Enroll MOK", "Enroll key from disk"]; pick: 1 }
                        BlueScreen { caption: look.tr("3. Pick Continue, then Yes"); options: ["View key 0", "Continue"]; pick: 1 }
                        BlueScreen { caption: look.tr("4. Type the one-time password, then pick Reboot"); options: ["Password: ********", "Reboot"]; pick: 1 }
                    }

                    // ---- A new recovery key
                    ColumnLayout {
                        visible: win.step === "new-key"
                        Layout.fillWidth: true
                        spacing: 10
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: keyText.implicitHeight + 32
                            radius: 12
                            color: look.alpha(look.raised, 0.6)
                            border.width: 1
                            border.color: look.border
                            Text {
                                id: keyText
                                anchors.centerIn: parent
                                readonly property string whole: win.groups.slice(0, 4).join("-") + "-\n" + win.groups.slice(4).join("-")
                                text: keySaved.checked ? whole.replace(/[a-z]/g, "•") : whole
                                color: look.text
                                font.family: "monospace"
                                font.pixelSize: win.sized(18)
                                lineHeight: 1.3
                                horizontalAlignment: Text.AlignHCenter
                            }
                        }
                        Tick { id: keySaved; text: look.tr("I have saved the recovery key somewhere other than this computer") }
                        Dim { visible: keySaved.checked; text: look.tr("The key is covered now. Read these two parts from your copy:") }
                        RowLayout {
                            visible: keySaved.checked
                            spacing: 10
                            Field { id: partA; placeholderText: look.tr("Group 3 (first line)"); Accessible.name: placeholderText }
                            Field { id: partB; placeholderText: look.tr("Group 6 (second line)"); Accessible.name: placeholderText }
                        }
                        Dim {
                            visible: keySaved.checked && !win.keyRight && partA.text.length >= 8 && partB.text.length >= 8
                            color: "#EBCB8B"
                            text: look.tr("That is not what the key says. Untick the box to see it again.")
                        }
                    }

                    // ---- What has to be typed
                    Tick {
                        id: stillHaveKey
                        visible: win.step === "bind-tpm"
                        text: look.tr("I still have my recovery key. It is the way in if this computer's parts change and I forget the passphrase.")
                    }
                    Field {
                        id: secret
                        visible: !guard.live && (win.needsOneTime || win.needsPassphrase)
                        placeholderText: win.needsOneTime ? look.tr("One-time password: small letters and digits") : look.tr("Your disk passphrase")
                        // The one-time password is typed blind on the blue screen later: show it here.
                        echoMode: win.needsOneTime ? TextInput.Normal : TextInput.Password
                        Accessible.name: placeholderText
                        onVisibleChanged: if (visible) forceActiveFocus()
                        Component.onCompleted: if (visible) forceActiveFocus()
                        onAccepted: if (primary.ready) primary.go()
                    }
                    Dim {
                        visible: win.needsOneTime && !guard.live && secret.text !== "" && text !== ""
                        color: "#EBCB8B"
                        text: guard.passwordProblem(secret.text)
                    }

                    // ---- The summary
                    ColumnLayout {
                        visible: win.step === "done" && !guard.live
                        Layout.fillWidth: true
                        spacing: 8
                        Repeater {
                            model: win.lines
                            delegate: Rectangle {
                                required property var modelData
                                Layout.fillWidth: true
                                implicitHeight: Math.max(52, lineRow.implicitHeight + 20)
                                radius: 12
                                color: look.alpha(look.raised, 0.6)
                                border.width: 1
                                border.color: look.border
                                RowLayout {
                                    id: lineRow
                                    anchors.fill: parent
                                    anchors.leftMargin: 16
                                    anchors.rightMargin: 16
                                    spacing: 12
                                    Text {
                                        text: modelData.good === true ? "✓" : modelData.good === false ? "!" : "–"
                                        color: modelData.good === true ? look.positive : modelData.good === false ? "#EBCB8B" : look.dim
                                        font.pixelSize: win.sized(17)
                                        font.weight: Font.Bold
                                        Layout.preferredWidth: 18
                                        horizontalAlignment: Text.AlignHCenter
                                    }
                                    Body { text: modelData.label; Layout.fillWidth: false; Layout.preferredWidth: 160; font.weight: Font.DemiBold; lineHeight: 1 }
                                    Body { text: modelData.value; lineHeight: 1; color: look.dim; horizontalAlignment: Text.AlignRight }
                                }
                                Accessible.role: Accessible.StaticText
                                Accessible.name: modelData.label + ": " + modelData.value
                            }
                        }
                        Dim {
                            visible: win.facts.choice === "tpm" && !win.facts.tpm_usable && win.facts.encrypted === true
                            text: look.tr("Automatic unlocking was picked in the installer, but no usable TPM 2.0 is there now. It may be switched off in the firmware settings (fTPM, PTT or Security Device). Until then, the passphrase opens the disk.")
                        }
                        Dim {
                            visible: win.facts.encrypted === false
                            text: look.tr("Encryption can only be turned on by installing again.")
                        }
                        Dim {
                            visible: win.facts.tpm_bound === true
                            text: look.tr("After some firmware or Secure Boot updates the disk asks for the passphrase once. This window then offers to set automatic unlocking up again.")
                        }
                        Flow {
                            Layout.fillWidth: true
                            Layout.topMargin: 4
                            spacing: 10
                            StoreButton {
                                shell: look
                                visible: win.facts.encrypted === true && win.facts.recovery_key === false
                                text: look.tr("Add a recovery key…")
                                primary: true
                                onClicked: { keySaved.checked = false; partA.text = ""; partB.text = ""; guard.makeKey(); if (guard.newKey !== "") win.pageOverride = "new-key" }
                            }
                            StoreButton {
                                shell: look
                                visible: guard.canBind
                                text: look.tr("Unlock automatically…")
                                onClicked: win.pageOverride = "bind-tpm"
                            }
                            StoreButton {
                                shell: look
                                visible: win.facts.tpm_bound === true
                                busy: guard.busy
                                text: look.tr("Go back to typing the passphrase")
                                onClicked: guard.act("unbind-tpm", "")
                            }
                        }
                    }

                    Rectangle {
                        visible: guard.error !== ""
                        Layout.fillWidth: true
                        implicitHeight: errorText.implicitHeight + 24
                        radius: 12
                        color: look.alpha("#BF616A", 0.18)
                        border.width: 1
                        border.color: "#BF616A"
                        Body { id: errorText; x: 14; y: 12; width: parent.width - 28; text: guard.error }
                        onVisibleChanged: {
                            if (!visible) return
                            win.contentItem.Accessible.announce(guard.error)
                            Qt.callLater(() => page.contentY = Math.max(0, page.contentHeight - page.height))
                        }
                    }
                }
            }

            // ---- What to do
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 64
                color: look.alpha(look.panel, 0.7)
                Rectangle { width: parent.width; height: 1; color: look.alpha(look.border, 0.8) }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 20
                    anchors.rightMargin: 20
                    spacing: 10

                    readonly property bool offers: !guard.live && win.step !== "done" && win.pageOverride === ""
                    id: buttons

                    StoreButton {
                        shell: look
                        visible: buttons.offers
                        text: look.tr("Remind me later")
                        onClicked: { guard.later(7); win.close() }
                    }
                    StoreButton {
                        shell: look
                        visible: buttons.offers
                        text: look.tr("Do not remind me")
                        onClicked: { guard.later(-1); win.close() }
                    }
                    StoreButton {
                        shell: look
                        visible: win.pageOverride !== ""
                        text: look.tr("Back")
                        onClicked: { win.pageOverride = ""; secret.text = ""; guard.forgetKey() }
                    }
                    Item { Layout.fillWidth: true }

                    Dim { visible: guard.busy; Layout.fillWidth: false; text: look.tr("Working…") }
                    StoreButton {
                        shell: look
                        visible: win.step === "bind-tpm" && win.pageOverride === "" || win.step === "test-tpm"
                        busy: guard.busy
                        text: look.tr("Keep typing the passphrase")
                        onClicked: guard.act("unbind-tpm", "")
                    }
                    StoreButton {
                        shell: look
                        visible: win.step === "confirm-key"
                        text: look.tr("Choose another password")
                        onClicked: win.pageOverride = "request-key"
                    }
                    StoreButton {
                        id: primary
                        shell: look
                        primary: true
                        busy: guard.busy
                        readonly property bool ready: !guard.busy
                            && (!win.windowsWarning || windowsReady.checked)
                            && (!win.needsOneTime || guard.passwordProblem(secret.text) === "")
                            && (win.step !== "bind-tpm" || (stillHaveKey.checked && secret.text !== ""))
                            && (win.step !== "new-key" || (keySaved.checked && win.keyRight && secret.text !== ""))
                        enabled: ready
                        opacity: ready || busy ? 1 : 0.45
                        text: guard.live || win.step === "done" ? look.tr("Close")
                            : win.step === "not-managed" ? look.tr("Set up signing")
                            : win.step === "enroll-keys" ? look.tr("Put in the keys")
                            : win.step === "request-key" ? look.tr("Ask at the next restart")
                            : win.step === "turn-on-secure-boot" ? look.tr("Restart into the firmware settings")
                            : win.step === "bind-tpm" ? look.tr("Unlock automatically")
                            : win.step === "test-tpm" && guard.testFailed ? look.tr("Set it up again")
                            : win.step === "new-key" ? look.tr("Add this key to the disk")
                            : look.tr("Restart now")
                        function go() {
                            if (guard.live || win.step === "done") win.close()
                            else if (win.step === "not-managed") guard.act("setup", "")
                            else if (win.step === "enroll-keys") guard.act("enroll-keys", "")
                            else if (win.step === "request-key") guard.act("request-key", secret.text)
                            else if (win.step === "turn-on-secure-boot") guard.restart(true)
                            else if (win.step === "bind-tpm") guard.act("bind-tpm", secret.text)
                            else if (win.step === "test-tpm" && guard.testFailed) win.pageOverride = "bind-tpm"
                            else if (win.step === "new-key") guard.act("add-recovery-key", secret.text)
                            else if (win.step === "confirm-key" || win.step === "test-tpm" || win.step === "restart-signed") guard.restart(false)
                        }
                        onClicked: go()
                    }
                }
            }
        }

    }

    ResizeHandles { window: win }
}
