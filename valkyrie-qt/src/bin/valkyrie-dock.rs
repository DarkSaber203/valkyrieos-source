//! The taskbar: a floating bar across the bottom of the screen. Launcher and apps on the left;
//! the notification area, system icons, the clock (which opens the calendar and notifications)
//! and the power button on the right. The page is qml/Taskbar.qml.

fn main() {
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Dock", "Taskbar.qml"));
}
