import QtQuick
import QtQuick.Window

// Edge and corner resize strips for frameless windows: dragging starts a compositor resize.
Item {
    id: root
    required property var window
    property int edge: 8
    property int corner: 14

    anchors.fill: parent
    z: 1000
    visible: window.visibility !== Window.Maximized && window.visibility !== Window.FullScreen

    // Edges first, corners after so corners always take priority near the vertices.
    Repeater {
        model: [
            { e: Qt.LeftEdge,                  x: 0,           y: root.corner,  w: root.edge,   h: -2 * root.corner, c: Qt.SizeHorCursor },
            { e: Qt.RightEdge,                 x: -root.edge,  y: root.corner,  w: root.edge,   h: -2 * root.corner, c: Qt.SizeHorCursor },
            { e: Qt.TopEdge,                   x: root.corner, y: 0,            w: -2 * root.corner, h: root.edge,   c: Qt.SizeVerCursor },
            { e: Qt.BottomEdge,                x: root.corner, y: -root.edge,   w: -2 * root.corner, h: root.edge,   c: Qt.SizeVerCursor },
            { e: Qt.TopEdge | Qt.LeftEdge,     x: 0,           y: 0,            w: root.corner, h: root.corner,      c: Qt.SizeFDiagCursor },
            { e: Qt.BottomEdge | Qt.RightEdge, x: -root.corner, y: -root.corner, w: root.corner, h: root.corner,     c: Qt.SizeFDiagCursor },
            { e: Qt.TopEdge | Qt.RightEdge,    x: -root.corner, y: 0,           w: root.corner, h: root.corner,      c: Qt.SizeBDiagCursor },
            { e: Qt.BottomEdge | Qt.LeftEdge,  x: 0,           y: -root.corner, w: root.corner, h: root.corner,      c: Qt.SizeBDiagCursor },
        ]
        delegate: MouseArea {
            required property var modelData
            x: modelData.x < 0 ? root.width + modelData.x : modelData.x
            y: modelData.y < 0 ? root.height + modelData.y : modelData.y
            width: Math.max(0, modelData.w <= 0 ? root.width + modelData.w : modelData.w)
            height: Math.max(0, modelData.h <= 0 ? root.height + modelData.h : modelData.h)
            cursorShape: modelData.c
            onPressed: root.window.startSystemResize(modelData.e)
        }
    }
}
