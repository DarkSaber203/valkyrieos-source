import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// A month to look at, today ringed in the accent colour. The arrows go to other months;
// today() comes back.
Rectangle {
    id: root
    required property var shell
    property date now: new Date()
    property int month: now.getMonth()
    property int year: now.getFullYear()
    property date picked: now
    readonly property int firstWeekday: shell.calendarWeekStart === 1 ? 0
        : shell.calendarWeekStart === 2 ? 1 : Qt.locale().firstDayOfWeek % 7
    readonly property var monthDates: {
        const first = new Date(year, month, 1)
        const offset = (first.getDay() - firstWeekday + 7) % 7
        const start = new Date(year, month, 1 - offset)
        let dates = []
        for (let i = 0; i < 42; i++)
            dates.push(new Date(start.getFullYear(), start.getMonth(), start.getDate() + i))
        return dates
    }

    function weekdayName(index) {
        // JavaScript numbers Sunday as 0; QLocale's weekday enum is Monday=1 through Sunday=7.
        const jsDay = (firstWeekday + index) % 7
        return Qt.locale().dayName(jsDay === 0 ? 7 : jsDay, Locale.ShortFormat)
    }

    function today() {
        now = new Date()
        month = now.getMonth()
        year = now.getFullYear()
        picked = now
    }
    function step(by) {
        let m = month + by
        year += Math.floor(m / 12)
        month = ((m % 12) + 12) % 12
    }

    implicitHeight: column.implicitHeight + 16
    radius: 14
    color: shell.panel
    border.width: 1
    border.color: shell.border

    ColumnLayout {
        id: column
        anchors.fill: parent
        anchors.margins: 8
        spacing: 4

        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 4
            Text {
                text: Qt.locale().standaloneMonthName(root.month) + " " + root.year
                color: root.shell.text
                font.family: "Inter"
                font.pixelSize: Math.round(13 * root.shell.textScale)
                font.weight: Font.DemiBold
                Layout.fillWidth: true
            }
            Repeater {
                model: [["go-previous-symbolic", -1, "Previous month"], ["go-next-symbolic", 1, "Next month"]]
                delegate: Rectangle {
                    required property var modelData
                    width: 26; height: 26
                    radius: 13
                    color: arrow.containsMouse ? root.shell.alpha(root.shell.raised, 0.9) : "transparent"
                    IconImage {
                        anchors.centerIn: parent
                        name: modelData[0]
                        width: 14; height: 14
                        sourceSize: Qt.size(14, 14)
                        color: root.shell.text
                    }
                    MouseArea {
                        id: arrow
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.step(modelData[1])
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: root.shell.tr(modelData[2])
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 2
            // The same width for each day, so the names stand over their columns.
            uniformCellSizes: true
            Repeater {
                model: 7
                delegate: Text {
                    required property int index
                    Layout.fillWidth: true
                    text: root.weekdayName(index)
                    color: root.shell.dim
                    font.family: "Inter"
                    font.pixelSize: Math.round(11 * root.shell.textScale)
                    horizontalAlignment: Text.AlignHCenter
                }
            }
        }
        GridLayout {
            id: grid
            Layout.fillWidth: true
            Layout.preferredHeight: 6 * 28 + 5 * rowSpacing
            columns: 7
            rowSpacing: 2
            columnSpacing: 2
            uniformCellWidths: true
            Repeater {
                model: root.monthDates
                delegate: Rectangle {
                    id: cell
                    required property var modelData
                    readonly property date cellDate: modelData
                    readonly property bool inDisplayedMonth: cellDate.getMonth() === root.month
                    readonly property bool isToday: cellDate.toDateString() === root.now.toDateString()
                    readonly property bool isPicked: cellDate.toDateString() === root.picked.toDateString()
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    implicitHeight: 28
                    implicitWidth: 28
                    radius: 8
                    color: isPicked ? root.shell.alpha(root.shell.accent, 0.9) : "transparent"
                    border.width: isToday && !isPicked ? 1 : 0
                    border.color: root.shell.accent
                    Text {
                        anchors.centerIn: parent
                        text: cell.cellDate.getDate()
                        color: cell.isPicked ? root.shell.bg
                            : cell.inDisplayedMonth ? root.shell.text : root.shell.alpha(root.shell.dim, 0.6)
                        font.family: "Inter"
                        font.pixelSize: Math.round(12 * root.shell.textScale)
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.picked = cell.cellDate
                    }
                    Accessible.role: Accessible.Button
                    Accessible.name: Qt.formatDate(cell.cellDate, "dddd, d MMMM yyyy")
                }
            }
        }
    }
}
