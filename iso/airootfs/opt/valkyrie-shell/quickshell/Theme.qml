pragma Singleton
import QtQuick

QtObject {
    readonly property color obsidian:      "#D90D0F14"
    readonly property color obsidianSolid: "#0D0F14"
    readonly property color fjord:         "#CC161A22"
    readonly property color fjordLight:    "#CC222834"
    readonly property color frostBorder:   "#992E3440"
    readonly property color glacier:       "#ECEFF4"
    readonly property color slateText:     "#A3B1C2"
    readonly property color amber:         "#EBCB8B"
    readonly property color crimson:       "#BF616A"

    // Reactive mood accents
    property string currentMood: "ice"
    property color ice:    "#88C0D0"
    property color aurora: "#8FBCBB"

    function setMood(mood) {
        currentMood = mood
        if (mood === "amber") {
            ice = "#EBCB8B"
            aurora = "#D08770"
        } else if (mood === "crimson") {
            ice = "#BF616A"
            aurora = "#B48EAD"
        } else {
            ice = "#88C0D0"
            aurora = "#8FBCBB"
        }
    }

    // Shared Nordic fluid motion tokens
    readonly property int animFast: 140
    readonly property int animMed:  240
    readonly property int animSlow: 340

    readonly property string fontSans: "Inter, Noto Sans, sans-serif"
    readonly property string fontMono: "JetBrainsMono Nerd Font, monospace"
}
