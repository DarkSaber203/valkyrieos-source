import QtQuick
import QtQuick.Dialogs
import QtQuick.Controls.impl

// Something only one Settings page has: `name` says which, `info` is what Rust sent for it,
// and `act(value)` sends a choice back.
Item {
    id: root
    required property var shell
    required property var backend
    required property string name
    required property var info
    required property int action

    implicitHeight: shown.item ? shown.item.implicitHeight : 0

    function act(value) { backend.act(action, JSON.stringify(value)) }
    function fileUri(path) { return "file://" + encodeURI(path).replace(/#/g, "%23").replace(/\?/g, "%3F") }

    Loader {
        id: shown
        width: root.width
        sourceComponent: {
            switch (root.name) {
            case "themes": return themesView
            case "accents": return accentsView
            case "wallpapers": return wallpapersView
            case "dayparts": return daypartsView
            case "batteryHistory": return batteryView
            case "batteryUse": return batteryUseView
            case "screens": return screensView
            case "orientation": return orientationView
            case "shortcuts": return shortcutsView
            case "users": return usersView
            case "about": return aboutView
            }
            return null
        }
    }

    // A tile that can be chosen: drawn with a ring in the accent colour when it is the current one.
    component Choosable: Rectangle {
        id: tile
        property bool current: false
        property string label: ""
        readonly property alias hovered: tileArea.containsMouse
        signal chosen()
        radius: 12
        color: "transparent"
        border.width: current ? 3 : (tileArea.containsMouse || activeFocus ? 2 : 0)
        border.color: current ? root.shell.accent : root.shell.alpha(root.shell.text, 0.5)
        scale: tileArea.pressed ? 0.96 : 1
        Behavior on scale { NumberAnimation { duration: 100 } }
        activeFocusOnTab: true
        Keys.onSpacePressed: chosen()
        Keys.onReturnPressed: chosen()
        MouseArea {
            id: tileArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: tile.chosen()
        }
        Accessible.role: Accessible.RadioButton
        Accessible.checkable: true
        Accessible.checked: current
        Accessible.name: label
        Accessible.onPressAction: chosen()
    }

    Component {
        id: themesView
        Flow {
            spacing: 14
            Repeater {
                model: root.info.themes
                delegate: Column {
                    id: theme
                    required property var modelData
                    spacing: 6
                    readonly property var colors: modelData.colors
                    // Two colours blend in the middle; four make a hard split (high contrast).
                    readonly property var stops: colors.length === 2
                        ? [colors[0], Qt.tint(colors[0], root.shell.alpha(colors[1], 0.5)), Qt.tint(colors[0], root.shell.alpha(colors[1], 0.5)), colors[1]]
                        : colors.length === 3 ? [colors[0], colors[1], colors[1], colors[2]] : colors
                    Choosable {
                        width: 132; height: 76
                        current: theme.modelData.id === root.info.current
                        label: theme.modelData.name
                        onChosen: root.act(theme.modelData.id)
                        Rectangle {
                            anchors.fill: parent
                            anchors.margins: 5
                            radius: 8
                            border.width: 1
                            border.color: "#80808890"
                            gradient: Gradient {
                                orientation: Gradient.Horizontal
                                GradientStop { position: 0; color: theme.stops[0] }
                                GradientStop { position: 0.4999; color: theme.stops[1] }
                                GradientStop { position: 0.5; color: theme.stops[2] }
                                GradientStop { position: 1; color: theme.stops[3] }
                            }
                        }
                    }
                    Text {
                        width: 132
                        horizontalAlignment: Text.AlignHCenter
                        text: theme.modelData.name
                        color: root.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * root.shell.textScale)
                    }
                }
            }
        }
    }

    Component {
        id: accentsView
        Flow {
            spacing: 12
            Repeater {
                model: root.info.accents
                delegate: Choosable {
                    id: swatch
                    required property var modelData
                    width: 44; height: 44
                    radius: 22
                    current: modelData.name === root.info.current
                    label: modelData.name
                    onChosen: root.act(modelData.name)
                    Rectangle {
                        anchors.centerIn: parent
                        width: 32; height: 32
                        radius: 16
                        color: swatch.modelData.color
                    }
                }
            }
        }
    }

    Component {
        id: wallpapersView
        Column {
            id: wpWrap
            spacing: 12
            function localPath(url) {
                const s = url.toString()
                return s.startsWith("file://") ? decodeURIComponent(s.slice(7)) : s
            }
            FileDialog {
                id: pictureDialog
                title: root.shell.tr("Choose a wallpaper")
                nameFilters: [root.shell.tr("Pictures") + " (*.jpg *.jpeg *.png *.webp *.JPG *.JPEG *.PNG *.WEBP)"]
                onAccepted: root.act({ picture: wpWrap.localPath(selectedFile) })
            }
            FolderDialog {
                id: folderDialog
                title: root.shell.tr("Add a folder of wallpapers")
                onAccepted: root.act({ folder: wpWrap.localPath(selectedFolder) })
            }

            // Plasma-style gallery header: "Images" on left, "+ Add..." & "+ Add folder..." on right
            Item {
                width: wpWrap.width
                height: 32
                Text {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.shell.tr("Images")
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(15 * root.shell.textScale)
                    font.weight: Font.DemiBold
                }
                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 8
                    StoreButton {
                        shell: root.shell
                        text: "+ " + root.shell.tr("Add picture…")
                        onClicked: pictureDialog.open()
                    }
                    StoreButton {
                        shell: root.shell
                        text: "+ " + root.shell.tr("Add folder…")
                        onClicked: folderDialog.open()
                    }
                }
            }

            Flow {
                id: gallery
                width: wpWrap.width
                spacing: 14
                Repeater {
                    model: root.info.pictures
                    delegate: Column {
                        id: cardCol
                        required property var modelData
                        spacing: 5
                        width: 176
                        Choosable {
                            id: picture
                            width: 176; height: 102
                            current: cardCol.modelData.active
                            label: cardCol.modelData.title || cardCol.modelData.path.split("/").pop()
                            onChosen: root.act(cardCol.modelData.path)
                            Image {
                                anchors.fill: parent
                                anchors.margins: 4
                                source: root.fileUri(cardCol.modelData.path)
                                sourceSize: Qt.size(336, 192)
                                fillMode: Image.PreserveAspectCrop
                                asynchronous: true
                                cache: true
                            }
                            // Hover action button: open containing folder in Yggdrasil
                            Rectangle {
                                visible: cardCol.modelData.active || picture.hovered || folderBtnArea.containsMouse
                                anchors.right: parent.right
                                anchors.bottom: parent.bottom
                                anchors.margins: 8
                                width: 26; height: 26; radius: 7
                                color: folderBtnArea.containsMouse ? root.shell.accent : root.shell.alpha(root.shell.bg, 0.85)
                                border.width: 1; border.color: root.shell.alpha(root.shell.border, 0.8)
                                IconImage {
                                    anchors.centerIn: parent
                                    name: "folder-open-symbolic"
                                    width: 14; height: 14; sourceSize: Qt.size(14, 14)
                                    color: folderBtnArea.containsMouse ? root.shell.accentInk : root.shell.text
                                }
                                MouseArea {
                                    id: folderBtnArea
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: root.act({ openFolder: cardCol.modelData.path })
                                }
                            }
                        }
                        Text {
                            width: 176
                            horizontalAlignment: Text.AlignHCenter
                            text: cardCol.modelData.title || cardCol.modelData.path.split("/").pop()
                            color: cardCol.modelData.active ? root.shell.accent : root.shell.text
                            font.family: "Inter"
                            font.pixelSize: Math.round(12 * root.shell.textScale)
                            font.weight: cardCol.modelData.active ? Font.DemiBold : Font.Normal
                            elide: Text.ElideRight
                        }
                    }
                }
            }
        }
    }

    Component {
        id: batteryUseView
        // Which apps used the battery in the last day: icon, name, a bar and the percent of a full battery.
        Column {
            spacing: 8
            Text {
                width: parent.width
                visible: !!root.info.empty
                text: root.shell.tr("Nothing yet: this fills in while the computer runs on battery.")
                color: root.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
                wrapMode: Text.Wrap
            }
            Text {
                visible: !root.info.empty
                text: root.shell.tr("On battery") + " " + root.info.time + " · " + root.info.used + "% " + root.shell.tr("used")
                color: root.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * root.shell.textScale)
            }
            Repeater {
                model: root.info.empty ? [] : (root.info.rows || [])
                delegate: Item {
                    id: useRow
                    required property var modelData
                    required property int index
                    width: parent.width
                    height: 40
                    readonly property real biggest: Math.max(0.1, root.info.rows[0].percent)
                    IconImage {
                        id: useIcon
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        width: 28
                        height: 28
                        name: useRow.modelData.icon
                        sourceSize: Qt.size(28, 28)
                    }
                    Text {
                        id: useName
                        anchors.left: useIcon.right
                        anchors.leftMargin: 12
                        anchors.right: usePercent.left
                        anchors.rightMargin: 12
                        y: 2
                        text: useRow.modelData.name
                        elide: Text.ElideRight
                        color: root.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(13 * root.shell.textScale)
                    }
                    Rectangle {
                        anchors.left: useName.left
                        anchors.right: useName.right
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 6
                        height: 5
                        radius: 2.5
                        color: root.shell.alpha(root.shell.text, 0.1)
                        Rectangle {
                            width: parent.width * Math.min(1, useRow.modelData.percent / useRow.biggest)
                            height: parent.height
                            radius: parent.radius
                            color: root.shell.accent
                        }
                    }
                    Text {
                        id: usePercent
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        width: 56
                        horizontalAlignment: Text.AlignRight
                        text: useRow.modelData.percent + "%"
                        color: root.shell.text
                        font.family: "Inter"
                        font.weight: Font.DemiBold
                        font.pixelSize: Math.round(13 * root.shell.textScale)
                    }
                }
            }
        }
    }

    Component {
        id: batteryView
        // Two charts of the last day: the charge (green while on the charger) and the power used.
        Column {
            spacing: 6
            readonly property real start: root.info.now - root.info.span
            readonly property real topRate: Math.max(1, ...root.info.rate.map(p => p[1]))
            component Chart: Canvas {
                id: chart
                property var points: []
                property real ceiling: 100
                property bool bars: false
                width: parent.width
                height: 110
                onPointsChanged: requestPaint()
                onWidthChanged: requestPaint()
                onPaint: {
                    const ctx = getContext("2d")
                    ctx.reset()
                    const w = width, h = height - 2
                    const x = t => (t - root.info.now + root.info.span) / root.info.span * w
                    const y = v => h - Math.min(1, v / ceiling) * (h - 4)
                    // Guide lines at the quarters.
                    ctx.strokeStyle = root.shell.alpha(root.shell.text, 0.12)
                    ctx.lineWidth = 1
                    for (let i = 0; i <= 4; i++) {
                        ctx.beginPath(); ctx.moveTo(0, Math.round(h * i / 4) + 0.5); ctx.lineTo(w, Math.round(h * i / 4) + 0.5); ctx.stroke()
                    }
                    if (bars) {
                        for (const p of points) {
                            ctx.fillStyle = p[2] ? root.shell.positive : root.shell.accent
                            ctx.fillRect(x(p[0]) - 1.5, y(p[1]), 3, h - y(p[1]))
                        }
                        return
                    }
                    for (let i = 1; i < points.length; i++) {
                        const a = points[i - 1], b = points[i]
                        ctx.strokeStyle = a[2] ? root.shell.positive : root.shell.accent
                        ctx.lineWidth = 2
                        ctx.beginPath(); ctx.moveTo(x(a[0]), y(a[1])); ctx.lineTo(x(b[0]), y(b[1])); ctx.stroke()
                        ctx.fillStyle = root.shell.alpha(a[2] ? root.shell.positive : root.shell.accent, 0.15)
                        ctx.beginPath(); ctx.moveTo(x(a[0]), h); ctx.lineTo(x(a[0]), y(a[1])); ctx.lineTo(x(b[0]), y(b[1])); ctx.lineTo(x(b[0]), h); ctx.fill()
                    }
                    // Held on to now.
                    if (points.length) {
                        const last = points[points.length - 1]
                        ctx.strokeStyle = last[2] ? root.shell.positive : root.shell.accent
                        ctx.setLineDash([3, 3])
                        ctx.beginPath(); ctx.moveTo(x(last[0]), y(last[1])); ctx.lineTo(w, y(last[1])); ctx.stroke()
                    }
                }
            }
            component Caption: Text {
                color: root.shell.dim
                font.family: "Inter"
                font.pixelSize: Math.round(12 * root.shell.textScale)
            }
            Caption { text: root.shell.tr("Charge") + " · 100%" }
            Chart { points: root.info.charge; ceiling: 100 }
            Caption { text: root.shell.tr("Power use") + " · " + parent.topRate.toFixed(1) + " W " + root.shell.tr("at most") }
            Chart { points: root.info.rate; ceiling: parent.topRate; bars: true }
            Row {
                width: parent.width
                Caption { width: parent.width / 2; text: root.shell.tr("24 hours ago") }
                Caption { width: parent.width / 2; horizontalAlignment: Text.AlignRight; text: root.shell.tr("Now") }
            }
            Row {
                spacing: 14
                Row {
                    spacing: 5
                    Rectangle { width: 10; height: 10; radius: 5; color: root.shell.positive; anchors.verticalCenter: parent.verticalCenter }
                    Caption { text: root.shell.tr("On the charger") }
                }
                Row {
                    spacing: 5
                    Rectangle { width: 10; height: 10; radius: 5; color: root.shell.accent; anchors.verticalCenter: parent.verticalCenter }
                    Caption { text: root.shell.tr("On battery") }
                }
            }
        }
    }

    Component {
        id: daypartsView
        // The four parts of the day, the one it is now marked.
        Flow {
            spacing: 12
            Repeater {
                model: root.info.parts
                delegate: Column {
                    id: part
                    required property var modelData
                    required property int index
                    readonly property bool now: {
                        const parts = root.info.parts
                        const next = parts[(index + 1) % parts.length].first
                        const hour = root.info.hour
                        return next > modelData.first ? hour >= modelData.first && hour < next
                            : hour >= modelData.first || hour < next
                    }
                    spacing: 4
                    Rectangle {
                        width: 176; height: 100
                        radius: 10
                        color: "transparent"
                        border.width: part.now ? 3 : 0
                        border.color: root.shell.accent
                        Image {
                            anchors.fill: parent
                            anchors.margins: 4
                            source: part.modelData.path ? "file://" + part.modelData.path : ""
                            sourceSize: Qt.size(332, 184)
                            fillMode: Image.PreserveAspectCrop
                            asynchronous: true
                        }
                    }
                    Text {
                        width: 176
                        horizontalAlignment: Text.AlignHCenter
                        text: part.modelData.name + (part.now ? " · " + root.shell.tr("now") : "")
                        color: root.shell.text
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * root.shell.textScale)
                        font.weight: part.now ? Font.DemiBold : Font.Normal
                    }
                    Text {
                        width: 176
                        horizontalAlignment: Text.AlignHCenter
                        text: part.modelData.hours
                        color: root.shell.dim
                        font.family: "Inter"
                        font.pixelSize: Math.round(11 * root.shell.textScale)
                    }
                }
            }
        }
    }

    Component {
        id: screensView
        // Plasma-style Display Configuration header: numbered colored tabs, Identify Screens button,
        // and interactive draggable monitor arrangement canvas.
        Column {
            id: dispWrap
            spacing: 12

            // Top bar: numbered colored monitor tabs + Identify Screens button (non-overlapping)
            Flow {
                width: dispWrap.width
                spacing: 8

                Repeater {
                    model: root.info.tabs || []
                    delegate: Rectangle {
                        id: tabCard
                        required property var modelData
                        width: Math.max(120, tabCol.implicitWidth + 24)
                        height: 44
                        radius: 8
                        color: modelData.selected ? root.shell.alpha(root.shell.accent, 0.22)
                                                  : (tabArea.containsMouse ? root.shell.alpha(root.shell.raised, 0.85) : root.shell.alpha(root.shell.raised, 0.5))
                        border.width: modelData.selected ? 1.5 : 1
                        border.color: modelData.selected ? root.shell.accent : root.shell.alpha(root.shell.border, 0.8)
                        Column {
                            id: tabCol
                            anchors.centerIn: parent
                            spacing: 3
                            Rectangle {
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: 18; height: 18; radius: 9
                                color: tabCard.modelData.badgeColor || root.shell.accent
                                Text {
                                    anchors.centerIn: parent
                                    text: tabCard.modelData.number
                                    color: "#1B1F27"
                                    font.family: "Inter"; font.pixelSize: 11; font.weight: Font.Bold
                                }
                            }
                            Text {
                                anchors.horizontalCenter: parent.horizontalCenter
                                text: tabCard.modelData.name
                                color: root.shell.text
                                font.family: "Inter"; font.pixelSize: Math.round(11 * root.shell.textScale)
                            }
                        }
                        MouseArea {
                            id: tabArea
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.act(tabCard.modelData.id)
                        }
                    }
                }

                Item {
                    width: idBtn.implicitWidth
                    height: 44
                    StoreButton {
                        id: idBtn
                        anchors.verticalCenter: parent.verticalCenter
                        shell: root.shell
                        text: root.shell.tr("Identify Screens")
                        onClicked: root.act({ identify: true })
                    }
                }
            }

            // Arrangement canvas
            Rectangle {
                id: canvasBox
                width: dispWrap.width
                height: (root.info.height || 200) + 12
                radius: 12
                color: root.shell.alpha(root.shell.panel, 0.85)
                border.width: 1
                border.color: root.shell.alpha(root.shell.border, 0.8)
                clip: true

                Item {
                    id: stage
                    width: 600
                    height: root.info.height || 200
                    anchors.centerIn: parent

                    Repeater {
                        model: root.info.screens || []
                        delegate: Rectangle {
                            id: screenBox
                            required property var modelData
                            x: modelData.x
                            y: modelData.y
                            width: Math.max(96, modelData.width)
                            height: Math.max(58, modelData.height)
                            radius: 8
                            color: modelData.selected ? root.shell.alpha(root.shell.accent, 0.22) : root.shell.alpha(root.shell.raised, 0.92)
                            border.width: modelData.selected ? 2 : 1
                            border.color: modelData.selected ? root.shell.accent : root.shell.border
                            z: dragArea.drag.active ? 10 : (modelData.selected ? 2 : 1)

                            // Accent bottom edge bar
                            Rectangle {
                                anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
                                anchors.margins: 1
                                height: 4
                                radius: 2
                                color: screenBox.modelData.selected ? root.shell.accent : root.shell.alpha(root.shell.text, 0.35)
                            }

                            // Colored numbered badge
                            Rectangle {
                                anchors.left: parent.left; anchors.top: parent.top; anchors.margins: 6
                                width: 20; height: 20; radius: 10
                                color: screenBox.modelData.badgeColor || root.shell.accent
                                Text {
                                    anchors.centerIn: parent
                                    text: screenBox.modelData.number
                                    color: "#1B1F27"
                                    font.family: "Inter"; font.pixelSize: 11; font.weight: Font.Bold
                                }
                            }

                            Column {
                                anchors.centerIn: parent
                                width: parent.width - 14
                                spacing: 2
                                Text {
                                    width: parent.width
                                    horizontalAlignment: Text.AlignHCenter
                                    text: screenBox.modelData.name
                                    color: root.shell.text
                                    font.family: "Inter"; font.pixelSize: Math.round(11 * root.shell.textScale); font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                                Text {
                                    width: parent.width
                                    horizontalAlignment: Text.AlignHCenter
                                    text: "(" + (screenBox.modelData.res || "") + ")"
                                    color: root.shell.dim
                                    font.family: "Inter"; font.pixelSize: Math.round(10 * root.shell.textScale)
                                }
                            }

                            MouseArea {
                                id: dragArea
                                anchors.fill: parent
                                cursorShape: root.info.draggable ? Qt.OpenHandCursor : Qt.PointingHandCursor
                                drag.target: root.info.draggable ? screenBox : null
                                drag.axis: Drag.XAndYAxis
                                drag.minimumX: 0
                                drag.maximumX: stage.width - screenBox.width
                                drag.minimumY: 0
                                drag.maximumY: stage.height - screenBox.height
                                property real startX: 0
                                property real startY: 0
                                onPressed: {
                                    startX = screenBox.x
                                    startY = screenBox.y
                                }
                                onClicked: root.act(screenBox.modelData.id)
                                onReleased: {
                                    if (!root.info.draggable)
                                        return
                                    if (Math.abs(screenBox.x - startX) < 3 && Math.abs(screenBox.y - startY) < 3)
                                        return
                                    const shrink = root.info.shrink || 0.1
                                    const ox = root.info.offsetX || 0
                                    const oy = root.info.offsetY || 0
                                    const lx = Math.round((screenBox.x - ox) / shrink)
                                    const ly = Math.round((screenBox.y - oy) / shrink)
                                    root.act({ move: { id: screenBox.modelData.id, x: lx, y: ly } })
                                }
                            }
                        }
                    }
                }

                Text {
                    visible: !!root.info.draggable
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    anchors.margins: 8
                    text: root.shell.tr("Drag screens to arrange")
                    color: root.shell.dim
                    font.family: "Inter"; font.pixelSize: Math.round(11 * root.shell.textScale)
                }
            }
        }
    }

    Component {
        id: orientationView
        // Plasma-style 4 visual icon buttons for 0°, 90°, 180°, 270° rotation
        Rectangle {
            width: root.width
            implicitHeight: 54
            radius: 12
            color: root.shell.alpha(root.shell.raised, 0.5)
            border.width: 1
            border.color: root.shell.alpha(root.shell.border, 0.65)
            Item {
                anchors.fill: parent
                anchors.leftMargin: 16
                anchors.rightMargin: 16
                Text {
                    anchors.left: parent.left
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.shell.tr("Orientation")
                    color: root.shell.text
                    font.family: "Inter"
                    font.pixelSize: Math.round(14 * root.shell.textScale)
                }
                Row {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6
                    Repeater {
                        model: [
                            { deg: 0, label: "Landscape", w: 22, h: 15 },
                            { deg: 90, label: "90°", w: 15, h: 22 },
                            { deg: 180, label: "180°", w: 22, h: 15 },
                            { deg: 270, label: "270°", w: 15, h: 22 },
                        ]
                        delegate: Rectangle {
                            id: oriBtn
                            required property var modelData
                            readonly property bool active: root.info.current === modelData.deg
                            width: 48; height: 34; radius: 8
                            color: active ? root.shell.alpha(root.shell.accent, 0.28)
                                          : (oriArea.containsMouse ? root.shell.alpha(root.shell.raised, 0.95) : root.shell.alpha(root.shell.panel, 0.8))
                            border.width: active ? 1.5 : 1
                            border.color: active ? root.shell.accent : root.shell.alpha(root.shell.border, 0.8)
                            Rectangle {
                                anchors.centerIn: parent
                                width: oriBtn.modelData.w; height: oriBtn.modelData.h
                                radius: 2
                                color: "transparent"
                                border.width: 1.5
                                border.color: oriBtn.active ? root.shell.accent : root.shell.text
                                // Indicator dot showing the bottom edge of the rotated display
                                Rectangle {
                                    width: 4; height: 4; radius: 2
                                    color: oriBtn.active ? root.shell.accent : root.shell.dim
                                    x: oriBtn.modelData.deg === 90 ? 2
                                     : oriBtn.modelData.deg === 270 ? parent.width - 6
                                     : (parent.width - width) / 2
                                    y: oriBtn.modelData.deg === 180 ? 2
                                     : oriBtn.modelData.deg === 0 ? parent.height - 6
                                     : (parent.height - height) / 2
                                }
                            }
                            MouseArea {
                                id: oriArea
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.act(oriBtn.modelData.deg)
                            }
                        }
                    }
                }
            }
        }
    }

    Component {
        id: shortcutsView
        SettingsShortcuts { shell: root.shell; info: root.info; onSent: (value) => root.act(value) }
    }
    Component {
        id: usersView
        SettingsUsers { shell: root.shell; info: root.info; onSent: (value) => root.act(value) }
    }
    Component {
        id: aboutView
        SettingsAbout { shell: root.shell; info: root.info; onSent: (value) => root.act(value) }
    }
}
