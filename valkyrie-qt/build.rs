use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let pages = ["qml/Taskbar.qml", "qml/BarButton.qml", "qml/AvatarCircle.qml", "qml/ValkyrieMenu.qml", "qml/BarSeparator.qml", "qml/Store.qml", "qml/StoreCard.qml", "qml/StoreIcon.qml", "qml/WindowBar.qml", "qml/ResizeHandles.qml", "qml/StoreButton.qml", "qml/StoreDialog.qml", "qml/Osd.qml", "qml/Launcher.qml", "qml/LauncherRow.qml", "qml/PanelButton.qml", "qml/PanelWindow.qml", "qml/QuickSettings.qml", "qml/QuickTile.qml", "qml/LevelSlider.qml", "qml/NetworksPopup.qml", "qml/BluetoothPopup.qml", "qml/AudioPopup.qml", "qml/BatteryPopup.qml", "qml/Notify.qml", "qml/NoticeCard.qml", "qml/NoticeCentre.qml", "qml/MonthCalendar.qml", "qml/Settings.qml", "qml/SettingsField.qml", "qml/SettingsItem.qml", "qml/SettingsControl.qml", "qml/SettingsSpecial.qml", "qml/SettingsShortcuts.qml", "qml/SettingsUsers.qml", "qml/SettingsAbout.qml", "qml/Welcome.qml", "qml/Files.qml", "qml/FilesSplitPane.qml", "qml/FilesPreview.qml", "qml/FilesDetails.qml", "qml/FilesSidebar.qml", "qml/FilesCombo.qml", "qml/FilesNetwork.qml", "qml/QuickLook.qml", "qml/Archive.qml", "qml/Viewer.qml", "qml/Overview.qml", "qml/Clipboard.qml", "qml/Switcher.qml", "qml/Search.qml", "qml/Emoji.qml", "qml/Hud.qml", "qml/Picker.qml", "qml/Desktop.qml", "qml/Monitor.qml", "qml/Notes.qml", "qml/Snip.qml", "qml/ScreencastPicker.qml"];
    CxxQtBuilder::new_qml_module(QmlModule::new("Valkyrie").qml_files(pages))
        .qt_module("Gui")
        .qt_module("Quick")
        .files(["src/shell.rs", "src/taskbar.rs", "src/tray.rs", "src/store.rs", "src/osd.rs", "src/launcher.rs", "src/quick.rs", "src/notify.rs", "src/settings.rs", "src/welcome.rs", "src/files.rs", "src/quicklook.rs", "src/archive.rs", "src/viewer.rs", "src/overview.rs", "src/clipboard.rs", "src/switcher.rs", "src/search.rs", "src/emoji.rs", "src/hud.rs", "src/picker.rs", "src/desktop.rs", "src/monitor.rs", "src/notes.rs", "src/snip.rs", "src/screencast_picker.rs"])
        .build();
}
