import Quickshell
import Quickshell.Io
import QtQuick

ShellRoot {
    id: root

    property int activeWorkspace: 1
    property bool hudVisible: true
    property bool launcherVisible: false
    property bool powerVisible: false
    property bool welcomeVisible: false
    property bool storeVisible: false
    property bool settingsVisible: false
    property bool gameMode: false

    // Live telemetry & connectivity state
    property int cpuPercent: 0
    property int gpuTemp: 0
    property string ramUsed: "0.0G"
    property string ramTotal: "0G"
    property real ramRatio: 0.0
    property var cpuHistory: [12, 16, 14, 22, 18, 25, 19, 18]
    property var gpuHistory: [40, 41, 42, 44, 43, 42, 41, 42]
    property string wifiName: "Offline"
    property bool btOn: false
    property string audioSink: "Default Audio"
    property int batPercent: -1
    property string batStatus: "AC"
    property string screenTime: "0m"

    readonly property string shellDir: Quickshell.env("VALKYRIE_SHELL_DIR") || "/opt/valkyrie-shell"

    function launchApp(cmd) {
        Quickshell.execDetached(["bash", "-c", cmd])
    }

    function openFilesAt(path) {
        Quickshell.execDetached(["valkyrie-files", path])
    }

    function toggleGameMode() {
        gameMode = !gameMode
        gameModeProc.running = true
    }

    function lockScreen() {
        lockScreenObj.locked = true
    }

    Process {
        command: ["pw-play", "/usr/share/sounds/valkyrieos/stereo/desktop-login.wav"]
        running: true
    }

    Process {
        command: ["bash", "-c", "[ ! -d /run/archiso/bootmnt ] && [ ! -f ~/.config/valkyrie-welcomed ]"]
        running: true
        onExited: (code, status) => {
            if (code === 0) root.welcomeVisible = true
        }
    }

    Process {
        id: ipcListener
        command: ["bash", "-c", "FIFO=/tmp/valkyrie_ipc; [ -p $FIFO ] || mkfifo $FIFO; while true; do if read -r line < $FIFO; then echo \"$line\"; fi; done"]
        running: true
        stdout: SplitParser {
            onRead: data => {
                const msg = data.trim()
                if (msg === "launcher") {
                    root.launcherVisible = !root.launcherVisible
                } else if (msg === "hud") {
                    root.hudVisible = !root.hudVisible
                } else if (msg === "files") {
                    Quickshell.execDetached(["valkyrie-files"])
                } else if (msg === "store") {
                    root.storeVisible = !root.storeVisible
                } else if (msg === "settings") {
                    root.settingsVisible = !root.settingsVisible
                } else if (msg === "lock") {
                    root.lockScreen()
                } else if (msg === "power") {
                    root.powerVisible = !root.powerVisible
                } else if (msg.startsWith("osd:")) {
                    const parts = msg.split(":")
                    if (parts.length === 3) {
                        osdWin.showOsd(parts[1], parseFloat(parts[2]) || 0)
                    }
                }
            }
        }
    }

    Process {
        id: gameModeProc
        command: ["bash", root.shellDir + "/scripts/gamemode-toggle.sh", root.gameMode ? "on" : "off"]
    }

    Process {
        id: telemetryProc
        command: ["bash", root.shellDir + "/scripts/telemetry.sh"]
        running: true
        stdout: SplitParser {
            onRead: data => {
                const parts = data.trim().split("|")
                if (parts.length >= 5) {
                    const c = parseInt(parts[0]) || 0
                    const g = parseInt(parts[1]) || 0
                    root.cpuPercent = c
                    root.gpuTemp = g
                    root.ramUsed = parts[2]
                    root.ramTotal = parts[3]
                    root.ramRatio = parseFloat(parts[4]) || 0.0

                    let ch = root.cpuHistory.slice(1)
                    ch.push(c)
                    root.cpuHistory = ch

                    let gh = root.gpuHistory.slice(1)
                    gh.push(g)
                    root.gpuHistory = gh
                }
            }
        }
    }

    Process {
        id: netProc
        command: ["bash", root.shellDir + "/scripts/net-bt-audio.sh", "status"]
        running: true
        stdout: SplitParser {
            onRead: data => {
                const p = data.trim().split("|")
                if (p.length >= 3) {
                    root.wifiName = p[0]
                    root.btOn = (p[1] === "yes")
                    root.audioSink = p[2]
                }
            }
        }
    }

    Process {
        id: batProc
        property bool doTick: false
        command: ["bash", root.shellDir + "/scripts/battery-screentime.sh", doTick ? "tick" : "read"]
        running: true
        stdout: SplitParser {
            onRead: data => {
                const p = data.trim().split("|")
                if (p.length >= 3) {
                    root.batPercent = parseInt(p[0])
                    root.batStatus = p[1]
                    root.screenTime = p[2]
                }
            }
        }
    }

    Timer {
        interval: 60000
        running: true
        repeat: true
        onTriggered: {
            if (!lockScreenObj.locked) {
                batProc.doTick = true
                batProc.running = true
            }
        }
    }

    Timer {
        interval: 2000
        running: true
        repeat: true
        onTriggered: {
            telemetryProc.running = true
            netProc.running = true
        }
    }

    DesktopLayer { shellRoot: root }
    TopBar { shellRoot: root }
    Dock { shellRoot: root }
    ValkyrieHud { shellRoot: root; visible: root.hudVisible }
    ValkyrieStore { shellRoot: root; visible: root.storeVisible }
    ValkyrieSettings { shellRoot: root; visible: root.settingsVisible }
    Launcher { shellRoot: root; visible: root.launcherVisible }
    PowerMenu { shellRoot: root; visible: root.powerVisible }
    Welcome { shellRoot: root; visible: root.welcomeVisible }
    Notifications {}
    Osd { id: osdWin }
    LockScreen { id: lockScreenObj }
}
