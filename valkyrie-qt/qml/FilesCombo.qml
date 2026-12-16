import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl

// A drop-down list in the theme's colours, for Files' search filters and Preferences.
ComboBox {
    id: combo
    required property var shell
    implicitWidth: Math.min(300, Math.max(190, widestOption.width + 56))
    implicitHeight: 34
    font.family: "Inter"
    font.pixelSize: Math.round(13 * shell.textScale)
    Accessible.name: displayText
    TextMetrics {
        id: widestOption
        font: combo.font
        text: combo.model && combo.model.length
            ? combo.model.reduce((a, b) => String(b).length > String(a).length ? b : a, "") : ""
    }
    background: Rectangle {
        radius: 10
        color: combo.hovered ? combo.shell.alpha(combo.shell.raised, 1)
            : combo.shell.alpha(combo.shell.raised, 0.85)
        border.width: combo.activeFocus ? 2 : 1
        border.color: combo.activeFocus ? combo.shell.accent : combo.shell.border
        opacity: combo.enabled ? 1 : 0.5
    }
    contentItem: Text {
        leftPadding: 12
        rightPadding: 30
        text: combo.displayText
        color: combo.shell.text
        font: combo.font
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    indicator: IconImage {
        x: combo.width - width - 10
        anchors.verticalCenter: parent.verticalCenter
        name: "pan-down-symbolic"
        width: 16
        height: 16
        sourceSize: Qt.size(16, 16)
        color: combo.shell.dim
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
            color: combo.shell.text
            font.family: combo.font.family
            font.pixelSize: combo.font.pixelSize
            font.weight: option.index === combo.currentIndex ? Font.DemiBold : Font.Normal
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
        }
        background: Rectangle {
            radius: 8
            color: option.highlighted ? combo.shell.alpha(combo.shell.accent, 0.22) : "transparent"
        }
    }
    popup: Popup {
        x: 0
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
            ScrollBar.vertical: ScrollBar { }
        }
        background: Rectangle {
            radius: 12
            color: combo.shell.panel
            border.width: 1
            border.color: combo.shell.border
        }
    }
}
