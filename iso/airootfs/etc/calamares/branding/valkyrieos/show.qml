import QtQuick 2.0
import calamares.slideshow 1.0

Presentation {
    id: presentation

    // Behind the slides, which Calamares keeps smaller than the page: otherwise that is white.
    Rectangle {
        anchors.fill: parent
        color: "#0D0F14"
        z: -1
    }

    function nextSlide() {
        presentation.goToNextSlide()
    }

    Timer {
        interval: 6000
        running: true
        repeat: true
        onTriggered: presentation.nextSlide()
    }

    Slide {
        Rectangle {
            anchors.fill: parent
            color: "#0D0F14"
            Column {
                anchors.centerIn: parent
                spacing: 12
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: "Installing ValkyrieOS"
                    color: "#ECEFF4"
                    font.pixelSize: 28
                    font.bold: true
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: "A Wayland-only Nordic desktop built on Arch & the CachyOS kernel."
                    color: "#88C0D0"
                    font.pixelSize: 15
                }
            }
        }
    }

    Slide {
        Rectangle {
            anchors.fill: parent
            color: "#0D0F14"
            Column {
                anchors.centerIn: parent
                spacing: 12
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: "Tuned for Daily Driving & Gaming"
                    color: "#ECEFF4"
                    font.pixelSize: 28
                    font.bold: true
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: "Gamescope, MangoHud and one-click Game Mode out of the box. Steam is one click away in the Store."
                    color: "#EBCB8B"
                    font.pixelSize: 15
                }
            }
        }
    }
}
