import QtQuick
import QtQuick.Window
import QtQuick.Layouts
import QtQuick.Controls.Basic
import Valkyrie

// System monitor: Processes, Performance (CPU/memory/network graphs), and Disks.
Window {
    id: win

    readonly property bool maximized: visibility === Window.Maximized

    title: "Thor — " + tr("System Monitor")
    width: 880
    height: 660
    minimumWidth: 620
    minimumHeight: 460
    visible: true
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    Shell { id: look }
    MonitorModel { id: mon }

    readonly property var processes: JSON.parse(mon.processesJson || "[]")
    readonly property var selectedProcess: JSON.parse(mon.selectedJson || "{}")
    readonly property var perf: JSON.parse(mon.perfJson || "{}")
    readonly property var disks: JSON.parse(mon.disksJson || "[]")
    property bool showSystemProcesses: true
    property bool userGroupExpanded: true
    property bool systemGroupExpanded: true
    readonly property var groupedProcessRows: {
        const userRows = []
        const systemRows = []
        for (const process of win.processes) {
            if (process.mine) userRows.push(process)
            else systemRows.push(process)
        }
        const rows = [{ kind: "group", id: "user", title: win.tr("Your processes"),
            count: userRows.length, expanded: win.userGroupExpanded }]
        if (win.userGroupExpanded) {
            for (const row of userRows) rows.push(row)
        }
        if (win.showSystemProcesses) {
            rows.push({ kind: "group", id: "system", title: win.tr("System and other users"),
                count: systemRows.length, expanded: win.systemGroupExpanded })
            if (win.systemGroupExpanded) {
                for (const row of systemRows) rows.push(row)
            }
        }
        return rows
    }

    function tr(t) { return look.tr(t) }
    function toggleProcessGroup(group) {
        if (group === "user") userGroupExpanded = !userGroupExpanded
        else if (group === "system") systemGroupExpanded = !systemGroupExpanded
    }

    Timer { interval: mon.refreshIntervalMs; running: true; repeat: true; onTriggered: mon.tick() }
    Timer { interval: 500; running: true; repeat: true; onTriggered: look.reload() }

    function askForceQuit() {
        const name = mon.checkForceQuit()
        if (!name) return
        forceDialog.text = tr("Force quit") + " " + name + "? " + tr("Anything unsaved in it is lost.")
        forceDialog.open()
    }
    function askEndProcessTree() {
        const name = mon.checkEndProcessTree()
        if (!name) return
        treeDialog.text = tr("End") + " " + name + " " + tr("and its child processes? Unsaved work may be lost.")
        treeDialog.open()
    }

    Shortcut {
        sequence: "Ctrl+F"
        onActivated: {
            if (mon.page !== "processes") mon.choosePage("processes")
            searchField.forceActiveFocus()
            searchField.selectAll()
        }
    }
    Shortcut {
        sequence: "Delete"
        enabled: mon.page === "processes" && !searchField.activeFocus
        onActivated: mon.endTask()
    }
    Shortcut {
        sequence: "Shift+Delete"
        enabled: mon.page === "processes" && !searchField.activeFocus
        onActivated: win.askForceQuit()
    }

    // ---- Filled line graph card (60 readings, newest on the right)
    component GraphCard: Rectangle {
        id: card
        property string heading: ""
        property string valueText: "—"
        property var points: []
        property real fixedTop: 0
        default property alias extra: extraBox.data

        radius: 14
        color: look.alpha(look.panel, 0.92)
        border.width: look.contrast ? 2 : 1
        border.color: look.contrast ? look.text : look.border
        implicitHeight: cardCol.implicitHeight + 24

        onPointsChanged: graphCanvas.requestPaint()

        ColumnLayout {
            id: cardCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            spacing: 8

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Text {
                    Layout.fillWidth: true
                    text: card.heading
                    color: look.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(14 * look.textScale)
                    font.weight: Font.DemiBold
                }
                Text {
                    text: card.valueText
                    color: look.accent
                    font.family: "Inter"
                    font.pixelSize: Math.round(18 * look.textScale)
                    font.weight: Font.Bold
                }
            }

            Canvas {
                id: graphCanvas
                Layout.fillWidth: true
                Layout.preferredHeight: 90
                onWidthChanged: requestPaint()
                onHeightChanged: requestPaint()
                onPaint: {
                    const ctx = getContext("2d")
                    const w = width
                    const h = height
                    ctx.clearRect(0, 0, w, h)
                    if (w <= 2 || h <= 2) return

                    // Faint guide lines at the quarters.
                    ctx.strokeStyle = look.alpha(look.accent, 0.14)
                    ctx.lineWidth = 1
                    ctx.beginPath()
                    for (let q = 1; q < 4; q++) {
                        const y = Math.round(h * q / 4) + 0.5
                        ctx.moveTo(0, y)
                        ctx.lineTo(w, y)
                    }
                    ctx.stroke()

                    const pts = card.points || []
                    if (pts.length === 0) return

                    const history = 60
                    let top = card.fixedTop
                    if (top <= 0) {
                        top = 1.0
                        for (let i = 0; i < pts.length; i++) {
                            if (pts[i] > top) top = pts[i]
                        }
                    }
                    const step = w / (history - 1)
                    const first = history - pts.length
                    function ptX(i) { return (first + i) * step }
                    function ptY(v) {
                        const frac = Math.max(0, Math.min(1, v / top))
                        return h - 2 - frac * (h - 4)
                    }

                    // Fill under line.
                    ctx.beginPath()
                    ctx.moveTo(ptX(0), ptY(pts[0]))
                    for (let i = 1; i < pts.length; i++) {
                        ctx.lineTo(ptX(i), ptY(pts[i]))
                    }
                    ctx.lineTo(ptX(pts.length - 1), h)
                    ctx.lineTo(ptX(0), h)
                    ctx.closePath()
                    ctx.fillStyle = look.alpha(look.accent, 0.18)
                    ctx.fill()

                    // Stroke top line.
                    ctx.beginPath()
                    ctx.moveTo(ptX(0), ptY(pts[0]))
                    for (let i = 1; i < pts.length; i++) {
                        ctx.lineTo(ptX(i), ptY(pts[i]))
                    }
                    ctx.strokeStyle = look.accent
                    ctx.lineWidth = 2
                    ctx.stroke()
                }
            }

            ColumnLayout {
                id: extraBox
                Layout.fillWidth: true
                spacing: 4
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        radius: win.maximized ? 0 : 18
        color: look.alpha(look.bg, look.windowOpacity)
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
                title: "Thor — " + win.tr("System Monitor")
                iconName: "utilities-system-monitor-symbolic"
            }

            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.leftMargin: 18
                Layout.rightMargin: 18
                Layout.bottomMargin: 16
                spacing: 10

                // ---- Tabs
                Row {
                    spacing: 4
                    Repeater {
                        model: [
                            { id: "processes", label: "Processes" },
                            { id: "performance", label: "Performance" },
                            { id: "disks", label: "Disks" }
                        ]
                        delegate: Rectangle {
                            id: tabBtn
                            required property var modelData
                            readonly property bool active: mon.page === modelData.id
                            height: 34
                            width: tabLbl.implicitWidth + 28
                            radius: 10
                            color: active ? look.alpha(look.accent, 0.24)
                                : tabArea.containsMouse ? look.alpha(look.raised, 0.85) : "transparent"
                            border.width: active ? 1 : 0
                            border.color: look.alpha(look.accent, 0.55)
                            Text {
                                id: tabLbl
                                anchors.centerIn: parent
                                text: win.tr(tabBtn.modelData.label)
                                color: tabBtn.active ? look.accent : look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                font.weight: tabBtn.active ? Font.DemiBold : Font.Normal
                            }
                            MouseArea {
                                id: tabArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: mon.choosePage(tabBtn.modelData.id)
                            }
                        }
                    }
                }

                // ---- Page 1: Processes
                ColumnLayout {
                    visible: mon.page === "processes"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 8

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 12
                        TextField {
                            id: searchField
                            Layout.fillWidth: true
                            placeholderText: win.tr("Search programs")
                            placeholderTextColor: look.dim
                            color: look.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(13 * look.textScale)
                            leftPadding: 12; rightPadding: 12; topPadding: 8; bottomPadding: 8
                            background: Rectangle {
                                radius: 10
                                color: look.panel
                                border.width: 1
                                border.color: searchField.activeFocus ? look.accent : look.border
                            }
                            onTextChanged: mon.updateFilter(text, everyoneCheck.checked)
                        }
                        CheckBox {
                            id: everyoneCheck
                            checked: win.showSystemProcesses
                            text: win.tr("Show system and other-user processes")
                            onToggled: {
                                win.showSystemProcesses = checked
                                mon.updateFilter(searchField.text, checked)
                            }
                            contentItem: Text {
                                leftPadding: everyoneCheck.indicator.width + 8
                                text: everyoneCheck.text
                                color: look.text
                                font.family: "Inter"
                                font.pixelSize: Math.round(13 * look.textScale)
                                verticalAlignment: Text.AlignVCenter
                            }
                        }
                    }

                    // Sortable column headers
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: 8
                        Layout.rightMargin: 8
                        spacing: 8

                        Repeater {
                            model: [
                                { id: "name", label: "Name", w: 0, right: false, wide: false },
                                { id: "pid", label: "PID", w: 64, right: true, wide: false },
                                { id: "cpu", label: "CPU", w: 72, right: true, wide: false },
                                { id: "memory", label: "Memory", w: 112, right: true, wide: false },
                                { id: "read", label: "Read/s", w: 76, right: true, wide: true },
                                { id: "write", label: "Write/s", w: 76, right: true, wide: true }
                            ]
                            delegate: Rectangle {
                                id: colHead
                                required property var modelData
                                readonly property bool active: mon.sortBy === modelData.id
                                visible: !modelData.wide || win.width >= 840
                                Layout.fillWidth: modelData.w === 0
                                Layout.preferredWidth: modelData.w > 0 ? modelData.w : -1
                                Layout.preferredHeight: 30
                                radius: 8
                                color: headArea.containsMouse ? look.alpha(look.raised, 0.7) : "transparent"
                                Text {
                                    anchors.fill: parent
                                    anchors.leftMargin: 6
                                    anchors.rightMargin: 6
                                    verticalAlignment: Text.AlignVCenter
                                    horizontalAlignment: colHead.modelData.right ? Text.AlignRight : Text.AlignLeft
                                    text: win.tr(colHead.modelData.label) + (colHead.active ? " ▾" : "")
                                    color: colHead.active ? look.accent : look.dim
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    font.weight: Font.DemiBold
                                }
                                MouseArea {
                                    id: headArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: mon.chooseSort(colHead.modelData.id)
                                }
                            }
                        }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: 12
                        color: look.alpha(look.panel, 0.85)
                        border.width: 1
                        border.color: look.border
                        clip: true

                        ListView {
                            id: procList
                            anchors.fill: parent
                            anchors.margins: 4
                            clip: true
                            spacing: 2
                            model: win.groupedProcessRows
                            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                            delegate: Rectangle {
                                id: pRow
                                required property var modelData
                                readonly property bool groupHeader: modelData.kind === "group"
                                readonly property bool selected: !groupHeader && mon.selectedPid === modelData.pid
                                width: procList.width - 8
                                height: groupHeader ? 34 : 48
                                radius: 8
                                color: groupHeader ? look.alpha(look.raised, 0.52)
                                    : selected ? look.alpha(look.accent, 0.24)
                                    : rowArea.containsMouse ? look.alpha(look.raised, 0.7) : "transparent"
                                border.width: groupHeader ? 1 : 0
                                border.color: look.border

                                Text {
                                    visible: pRow.groupHeader
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    verticalAlignment: Text.AlignVCenter
                                    text: (pRow.modelData.expanded ? "▾  " : "▸  ")
                                        + pRow.modelData.title + " (" + pRow.modelData.count + ")"
                                    color: look.text
                                    font.family: "Inter"
                                    font.pixelSize: Math.round(12 * look.textScale)
                                    font.weight: Font.DemiBold
                                }

                                RowLayout {
                                    visible: !pRow.groupHeader
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    anchors.rightMargin: 10
                                    spacing: 8
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 1
                                        Text {
                                            Layout.fillWidth: true
                                            text: pRow.modelData.name ?? ""  // group header rows have no such field
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(13 * look.textScale)
                                            elide: Text.ElideRight
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: pRow.modelData.user + " · " + pRow.modelData.state + " · " + pRow.modelData.threads + " " + win.tr("threads")
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(10 * look.textScale)
                                            elide: Text.ElideRight
                                        }
                                    }
                                    Text {
                                        Layout.preferredWidth: 64
                                        horizontalAlignment: Text.AlignRight
                                        text: pRow.modelData.pid ?? ""  // group header rows have no such field
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12 * look.textScale)
                                    }
                                    Text {
                                        Layout.preferredWidth: 72
                                        horizontalAlignment: Text.AlignRight
                                        text: pRow.modelData.cpu_text ?? ""  // group header rows have no such field
                                        color: look.text
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(13 * look.textScale)
                                    }
                                    Text {
                                        Layout.preferredWidth: 112
                                        horizontalAlignment: Text.AlignRight
                                        text: pRow.modelData.mem_text + " · " + pRow.modelData.mem_percent
                                        color: look.text
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(13 * look.textScale)
                                    }
                                    Text {
                                        visible: win.width >= 840
                                        Layout.preferredWidth: 76
                                        horizontalAlignment: Text.AlignRight
                                        text: pRow.modelData.io_read_text ?? ""  // group header rows have no such field
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12 * look.textScale)
                                    }
                                    Text {
                                        visible: win.width >= 840
                                        Layout.preferredWidth: 76
                                        horizontalAlignment: Text.AlignRight
                                        text: pRow.modelData.io_write_text ?? ""  // group header rows have no such field
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12 * look.textScale)
                                    }
                                }
                                MouseArea {
                                    id: rowArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: pRow.groupHeader ? Qt.PointingHandCursor : Qt.ArrowCursor
                                    onClicked: {
                                        if (pRow.groupHeader) win.toggleProcessGroup(pRow.modelData.id)
                                        else mon.selectPid(pRow.modelData.pid)
                                    }
                                }
                                ToolTip.visible: !pRow.groupHeader && rowArea.containsMouse
                                ToolTip.delay: 500
                                ToolTip.text: pRow.modelData.name + " (PID " + pRow.modelData.pid + ")\n" + pRow.modelData.command
                            }
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 8
                        Text {
                            Layout.fillWidth: true
                            text: mon.summaryText
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }
                        Text {
                            visible: mon.statusText !== ""
                            text: mon.statusText
                            color: look.dim
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * look.textScale)
                        }
                        StoreButton {
                            shell: look
                            text: win.tr("Details")
                            enabled: mon.selectedPid >= 0
                            onClicked: detailsPopup.open()
                        }
                        StoreButton {
                            shell: look
                            text: win.selectedProcess.state === win.tr("Stopped") ? win.tr("Resume") : win.tr("Suspend")
                            enabled: mon.canPause
                            onClicked: mon.toggleTask()
                        }
                        StoreButton {
                            shell: look
                            text: win.tr("End process tree")
                            enabled: mon.canStop
                            onClicked: win.askEndProcessTree()
                        }
                        StoreButton {
                            shell: look
                            text: win.tr("End task")
                            enabled: mon.canStop
                            onClicked: mon.endTask()
                        }
                        StoreButton {
                            shell: look
                            danger: true
                            text: win.tr("Force quit")
                            enabled: mon.canStop
                            onClicked: win.askForceQuit()
                        }
                    }
                }

                // ---- Page 2: Performance
                Flickable {
                    visible: mon.page === "performance"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    contentWidth: width
                    contentHeight: perfCol.implicitHeight
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    ColumnLayout {
                        id: perfCol
                        width: parent.width - 8
                        spacing: 12

                        RowLayout {
                            Layout.fillWidth: true
                            Text {
                                Layout.fillWidth: true
                                text: win.tr("Load average") + ": " + (win.perf.load_detail || "—")
                                    + "    ·    " + win.tr("Uptime") + ": " + (win.perf.uptime_text || "—")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                                wrapMode: Text.WordWrap
                            }
                            StoreButton {
                                id: updateSpeed
                                shell: look
                                text: win.tr("Update") + ": " + (mon.refreshIntervalMs / 1000) + "s"
                                onClicked: mon.cycleUpdateSpeed()
                            }
                        }

                        GraphCard {
                            Layout.fillWidth: true
                            heading: win.tr("Processor")
                            valueText: win.perf.cpu_value || "—"
                            points: win.perf.cpu_points || []
                            fixedTop: 1.0

                            Text {
                                Layout.fillWidth: true
                                text: win.perf.cpu_detail || ""
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(11 * look.textScale)
                                elide: Text.ElideRight
                            }

                            Flow {
                                Layout.fillWidth: true
                                spacing: 8
                                Repeater {
                                    model: win.perf.cores || []
                                    delegate: Item {
                                        id: coreBox
                                        required property real modelData
                                        required property int index
                                        width: 48
                                        height: 8
                                        Rectangle {
                                            anchors.fill: parent
                                            radius: 4
                                            color: look.alpha(look.raised, 0.9)
                                            Rectangle {
                                                width: Math.max(2, Math.round(parent.width * Math.max(0, Math.min(1, coreBox.modelData))))
                                                height: parent.height
                                                radius: 4
                                                color: look.accent
                                            }
                                        }
                                        MouseArea { id: coreHover; anchors.fill: parent; hoverEnabled: true }
                                        ToolTip.visible: coreHover.containsMouse
                                        ToolTip.text: win.tr("Core") + " " + (coreBox.index + 1) + ": " + Math.round(coreBox.modelData * 100) + "%"
                                    }
                                }
                            }
                        }

                        GraphCard {
                            Layout.fillWidth: true
                            heading: win.tr("Memory")
                            valueText: win.perf.mem_value || "—"
                            points: win.perf.mem_points || []
                            fixedTop: 1.0

                            Text {
                                text: win.perf.mem_detail || ""
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }
                            Text {
                                text: win.perf.mem_available || ""
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }
                            Text {
                                text: win.perf.swap_detail || ""
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            GraphCard {
                                Layout.fillWidth: true
                                heading: win.tr("Download")
                                valueText: win.perf.down_value || "—"
                                points: win.perf.down_points || []
                                fixedTop: 0
                            }
                            GraphCard {
                                Layout.fillWidth: true
                                heading: win.tr("Upload")
                                valueText: win.perf.up_value || "—"
                                points: win.perf.up_points || []
                                fixedTop: 0
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            GraphCard {
                                Layout.fillWidth: true
                                heading: win.tr("Disk read")
                                valueText: win.perf.disk_read_value || "—"
                                points: win.perf.disk_read_points || []
                                fixedTop: 0
                            }
                            GraphCard {
                                Layout.fillWidth: true
                                heading: win.tr("Disk write")
                                valueText: win.perf.disk_write_value || "—"
                                points: win.perf.disk_write_points || []
                                fixedTop: 0
                            }
                        }

                        GraphCard {
                            Layout.fillWidth: true
                            heading: win.perf.gpu_name || win.tr("GPU")
                            valueText: win.perf.gpu_value || "—"
                            points: win.perf.gpu_points || []
                            fixedTop: 1.0
                            Text {
                                Layout.fillWidth: true
                                text: win.perf.gpu_memory || win.tr("NVIDIA uses nvidia-smi; AMD/Intel use supported driver counters.")
                                color: look.dim
                                font.family: "Inter"
                                font.pixelSize: Math.round(12 * look.textScale)
                                wrapMode: Text.WordWrap
                            }
                        }
                    }
                }

                // ---- Page 3: Disks
                Flickable {
                    visible: mon.page === "disks"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    contentWidth: width
                    contentHeight: disksCol.implicitHeight
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    ColumnLayout {
                        id: disksCol
                        width: parent.width - 8
                        spacing: 10

                        Repeater {
                            model: win.disks
                            delegate: Rectangle {
                                id: dCard
                                required property var modelData
                                Layout.fillWidth: true
                                implicitHeight: dCol.implicitHeight + 24
                                radius: 14
                                color: look.alpha(look.panel, 0.92)
                                border.width: look.contrast ? 2 : 1
                                border.color: look.contrast ? look.text : look.border

                                ColumnLayout {
                                    id: dCol
                                    anchors.left: parent.left
                                    anchors.right: parent.right
                                    anchors.top: parent.top
                                    anchors.margins: 12
                                    spacing: 8
                                    RowLayout {
                                        Layout.fillWidth: true
                                        Text {
                                            Layout.fillWidth: true
                                            text: dCard.modelData.name
                                            color: look.text
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(14 * look.textScale)
                                            font.weight: Font.DemiBold
                                        }
                                        Text {
                                            text: dCard.modelData.mount
                                            color: look.dim
                                            font.family: "Inter"
                                            font.pixelSize: Math.round(12 * look.textScale)
                                        }
                                    }
                                    Rectangle {
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 8
                                        radius: 4
                                        color: look.alpha(look.raised, 0.9)
                                        Rectangle {
                                            width: Math.max(4, Math.round(parent.width * Math.max(0, Math.min(1, dCard.modelData.used))))
                                            height: parent.height
                                            radius: 4
                                            color: dCard.modelData.full ? "#BF616A" : look.accent
                                        }
                                    }
                                    Text {
                                        text: dCard.modelData.detail
                                        color: look.dim
                                        font.family: "Inter"
                                        font.pixelSize: Math.round(12 * look.textScale)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Popup {
        id: detailsPopup
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(600, parent ? parent.width - 48 : 600)
        height: Math.min(430, parent ? parent.height - 48 : 430)
        modal: true
        focus: true
        padding: 20
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        Overlay.modal: Rectangle { color: "#66000000" }
        background: Rectangle {
            radius: 18
            color: look.panel
            border.width: look.contrast ? 2 : 1
            border.color: look.alpha(look.accent, 0.35)
        }
        contentItem: ColumnLayout {
            spacing: 10
            Text {
                Layout.fillWidth: true
                text: win.tr("Process details") + " — " + (win.selectedProcess.name || "")
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(18 * look.textScale)
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                text: win.tr("PID") + ": " + (win.selectedProcess.pid !== undefined ? win.selectedProcess.pid : "—") + "    "
                    + win.tr("Parent PID") + ": " + (win.selectedProcess.ppid !== undefined ? win.selectedProcess.ppid : "—") + "    "
                    + win.tr("User") + ": " + (win.selectedProcess.user || "—")
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                wrapMode: Text.WordWrap
            }
            Text {
                Layout.fillWidth: true
                text: win.tr("State") + ": " + (win.selectedProcess.state || "—") + "    "
                    + win.tr("Threads") + ": " + (win.selectedProcess.threads || "—") + "    "
                    + win.tr("CPU priority") + ": " + (win.selectedProcess.priority !== undefined ? win.selectedProcess.priority : "—") + "    "
                    + win.tr("Nice") + ": " + (win.selectedProcess.nice !== undefined ? win.selectedProcess.nice : "—")
                color: look.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * look.textScale)
                wrapMode: Text.WordWrap
            }
            Text {
                Layout.fillWidth: true
                text: win.tr("CPU") + ": " + (win.selectedProcess.cpu_text || "—") + "    "
                    + win.tr("Memory") + ": " + (win.selectedProcess.mem_text || "—") + " (" + (win.selectedProcess.mem_percent || "—") + ")    "
                    + win.tr("Disk read") + ": " + (win.selectedProcess.io_read_text || "—") + "    "
                    + win.tr("Disk write") + ": " + (win.selectedProcess.io_write_text || "—")
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                wrapMode: Text.WordWrap
            }
            Text {
                text: win.tr("Command line")
                color: look.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * look.textScale)
                font.weight: Font.DemiBold
            }
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 10
                color: look.alpha(look.bg, 0.55)
                border.color: look.border
                clip: true
                Flickable {
                    anchors.fill: parent
                    anchors.margins: 10
                    contentWidth: Math.max(width, commandText.implicitWidth)
                    contentHeight: commandText.implicitHeight
                    clip: true
                    TextEdit {
                        id: commandText
                        width: parent.width
                        height: implicitHeight
                        text: win.selectedProcess.command || win.selectedProcess.name || "—"
                        color: look.dim
                        font.family: "monospace"
                        font.pixelSize: Math.round(12 * look.textScale)
                        wrapMode: TextEdit.WrapAnywhere
                        textFormat: TextEdit.PlainText
                        readOnly: true
                        selectByMouse: true
                    }
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                StoreButton { shell: look; text: win.tr("Close"); onClicked: detailsPopup.close() }
            }
        }
    }

    StoreDialog {
        id: treeDialog
        shell: look
        danger: true
        title: win.tr("End process tree")
        accept: win.tr("End process tree")
        onAccepted: mon.confirmEndProcessTree()
    }

    StoreDialog {
        id: forceDialog
        shell: look
        danger: true
        title: win.tr("Force quit")
        accept: win.tr("Force quit")
        onAccepted: mon.confirmForceQuit()
    }

    ResizeHandles { window: win }
}
