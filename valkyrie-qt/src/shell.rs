//! `Shell`, which every QML page creates: the theme's colours, the settings that change how
//! things look, translations and starting programs. It follows changes made in Settings.

use std::{pin::Pin, time::SystemTime};

use cxx_qt_lib::QString;
use valkyrie_core::{config::Settings, i18n, mime, odin, run, theme};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, bg)]
        #[qproperty(QString, panel)]
        #[qproperty(QString, raised)]
        #[qproperty(QString, border)]
        #[qproperty(QString, text)]
        #[qproperty(QString, dim)]
        #[qproperty(QString, accent)]
        #[qproperty(QString, accent_ink)]
        /// Green, for things that are fine (a full battery on the charger).
        #[qproperty(QString, positive)]
        #[qproperty(f64, window_opacity)]
        #[qproperty(f64, taskbar_opacity)]
        #[qproperty(bool, dock_auto_hide)]
        #[qproperty(bool, contrast)]
        #[qproperty(f64, text_scale)]
        #[qproperty(bool, clock_24h)]
        #[qproperty(bool, clock_seconds)]
        #[qproperty(i32, calendar_week_start)]
        #[qproperty(QString, calendar_second_timezone)]
        #[qproperty(bool, show_date)]
        #[qproperty(bool, show_battery_percent)]
        #[qproperty(bool, show_clipboard)]
        /// JSON object mapping tray item keys to "always", "relevant", or "hidden".
        #[qproperty(QString, tray_visibility)]
        /// JSON array of stable tray icon keys in user-selected order.
        #[qproperty(QString, tray_order)]
        #[qproperty(bool, do_not_disturb)]
        #[qproperty(i32, quiet_minutes)]
        #[qproperty(i32, icon_size)]
        #[qproperty(QString, icon_theme)]
        type Shell = super::ShellRust;

        /// The text in the person's language.
        #[qinvokable]
        fn tr(self: &Shell, text: &QString) -> QString;

        /// A colour (#RRGGBB) with some of it see-through, as #AARRGGBB.
        #[qinvokable]
        fn alpha(self: &Shell, colour: &QString, amount: f64) -> QString;

        /// Start a program with one argument (none when empty), without waiting for it.
        #[qinvokable]
        fn run(self: &Shell, program: &QString, argument: &QString);

        /// Start a shortcut declared in the application's installed desktop entry.
        #[qinvokable]
        fn launch_action(self: &Shell, app_id: &QString, action_id: &QString);

        /// Read the settings again if they changed.
        #[qinvokable]
        fn reload(self: Pin<&mut Shell>);

        /// Switch a yes/no shell setting such as "clock_24h", "clock_seconds" or "do_not_disturb".
        #[qinvokable]
        fn toggle(self: Pin<&mut Shell>, key: &QString);
        #[qinvokable]
        fn quiet_for(self: Pin<&mut Shell>, minutes: i32);
    }
}

pub struct ShellRust {
    bg: QString,
    panel: QString,
    raised: QString,
    border: QString,
    text: QString,
    dim: QString,
    accent: QString,
    accent_ink: QString,
    positive: QString,
    window_opacity: f64,
    taskbar_opacity: f64,
    dock_auto_hide: bool,
    contrast: bool,
    text_scale: f64,
    clock_24h: bool,
    clock_seconds: bool,
    calendar_week_start: i32,
    calendar_second_timezone: QString,
    show_date: bool,
    show_battery_percent: bool,
    show_clipboard: bool,
    tray_visibility: QString,
    tray_order: QString,
    do_not_disturb: bool,
    quiet_minutes: i32,
    fullscreen_focused: bool,
    icon_size: i32,
    icon_theme: QString,
    changed: Option<SystemTime>,
}

fn settings_changed() -> Option<SystemTime> {
    std::fs::metadata(valkyrie_core::config::directory().join("settings.conf")).and_then(|m| m.modified()).ok()
}

/// What the Rust side holds for a set of settings.
struct Look {
    colours: [String; 9],
    window_opacity: f64,
    taskbar_opacity: f64,
    dock_auto_hide: bool,
    contrast: bool,
    text_scale: f64,
    clock_24h: bool,
    clock_seconds: bool,
    calendar_week_start: i32,
    calendar_second_timezone: String,
    show_date: bool,
    show_battery_percent: bool,
    show_clipboard: bool,
    tray_visibility: String,
    tray_order: String,
    do_not_disturb: bool,
    quiet_minutes: i32,
    fullscreen_focused: bool,
    icon_size: i32,
    icon_theme: String,
}

fn look(settings: &Settings, fullscreen_focused: bool) -> Look {
    let t = theme::theme(&settings.theme);
    let contrast = settings.theme == "contrast";
    let accent = if contrast { theme::CONTRAST_ACCENT } else { theme::accent(&settings.accent) };
    let accent_ink = if contrast { "#000000" } else { "#1B1F27" };
    let positive = if t.id == "light" { "#3E7A3C" } else { "#A3BE8C" };
    Look {
        colours: [t.bg, t.panel, t.raised, t.border, t.text, t.dim, accent, accent_ink, positive].map(String::from),
        // See-through windows rely on Odin blurring what is behind them. Elsewhere (Yggdrasil on
        // another desktop) they are solid.
        window_opacity: if contrast || !theme::in_valkyrie_session() {
            1.0
        } else {
            f64::from(settings.window_opacity.clamp(40, 100)) / 100.0
        },
        taskbar_opacity: f64::from(settings.taskbar_opacity) / 100.0,
        dock_auto_hide: settings.dock_auto_hide,
        contrast,
        text_scale: f64::from(settings.text_size) / 100.0,
        clock_24h: settings.clock_24h,
        clock_seconds: settings.clock_seconds,
        calendar_week_start: i32::from(settings.calendar_week_start),
        calendar_second_timezone: settings.calendar_second_timezone.clone(),
        show_date: settings.dock_date,
        show_battery_percent: settings.dock_battery_percent,
        show_clipboard: settings.dock_clipboard,
        tray_visibility: serde_json::to_string(&settings.tray_visibility).unwrap_or_else(|_| "{}".into()),
        tray_order: serde_json::to_string(&settings.tray_order).unwrap_or_else(|_| "[]".into()),
        do_not_disturb: settings.do_not_disturb_active(fullscreen_focused),
        quiet_minutes: settings.quiet_minutes(),
        fullscreen_focused,
        icon_size: settings.dock_icons as i32,
        icon_theme: mime::icon_theme(),
    }
}

impl Default for ShellRust {
    fn default() -> Self {
        let changed = settings_changed();
        let fullscreen_focused = odin::fullscreen_focused();
        let l = look(&Settings::load(), fullscreen_focused);
        let [bg, panel, raised, border, text, dim, accent, accent_ink, positive] = l.colours.map(|c| QString::from(c.as_str()));
        Self {
            bg,
            panel,
            raised,
            border,
            text,
            dim,
            accent,
            accent_ink,
            positive,
            window_opacity: l.window_opacity,
            taskbar_opacity: l.taskbar_opacity,
            dock_auto_hide: l.dock_auto_hide,
            contrast: l.contrast,
            text_scale: l.text_scale,
            clock_24h: l.clock_24h,
            clock_seconds: l.clock_seconds,
            calendar_week_start: l.calendar_week_start,
            calendar_second_timezone: QString::from(l.calendar_second_timezone.as_str()),
            show_date: l.show_date,
            show_battery_percent: l.show_battery_percent,
            show_clipboard: l.show_clipboard,
            tray_visibility: QString::from(l.tray_visibility.as_str()),
            tray_order: QString::from(l.tray_order.as_str()),
            do_not_disturb: l.do_not_disturb,
            quiet_minutes: l.quiet_minutes,
            fullscreen_focused: l.fullscreen_focused,
            icon_size: l.icon_size,
            icon_theme: QString::from(l.icon_theme.as_str()),
            changed,
        }
    }
}

/// "#RRGGBB" and 0 to 1 as "#AARRGGBB", the form Qt reads.
pub fn with_alpha(colour: &str, amount: f64) -> String {
    let hex = colour.trim_start_matches('#');
    let hex = if hex.len() == 8 { &hex[2..] } else { hex };
    let alpha = (amount.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{alpha:02x}{hex}")
}

impl qobject::Shell {
    fn tr(&self, text: &QString) -> QString {
        QString::from(i18n::tr(&text.to_string()).as_str())
    }

    fn alpha(&self, colour: &QString, amount: f64) -> QString {
        QString::from(with_alpha(&colour.to_string(), amount).as_str())
    }

    fn launch_action(&self, app_id: &QString, action_id: &QString) {
        use valkyrie_core::desktop;
        let app_id = app_id.to_string();
        let action_id = action_id.to_string();
        std::thread::spawn(move || {
            if let Some(app) = desktop::find(&app_id) {
                desktop::launch_action(&app, &action_id);
            }
        });
    }

    fn run(&self, program: &QString, argument: &QString) {
        let argument = argument.to_string();
        let args: Vec<&str> = if argument.is_empty() { vec![] } else { vec![argument.as_str()] };
        run::start(&program.to_string(), &args);
    }

    fn reload(mut self: Pin<&mut Self>) {
        let now = settings_changed();
        let fullscreen_focused = odin::fullscreen_focused();
        let settings = Settings::load();
        let do_not_disturb = settings.do_not_disturb_active(fullscreen_focused);
        if now == self.changed && fullscreen_focused == self.fullscreen_focused
            && do_not_disturb == self.do_not_disturb && settings.quiet_minutes() == self.quiet_minutes {
            return;
        }
        self.as_mut().rust_mut().get_mut().changed = now;
        let l = look(&settings, fullscreen_focused);
        self.as_mut().rust_mut().get_mut().fullscreen_focused = fullscreen_focused;
        let [bg, panel, raised, border, text, dim, accent, accent_ink, positive] = l.colours.map(|c| QString::from(c.as_str()));
        self.as_mut().set_bg(bg);
        self.as_mut().set_panel(panel);
        self.as_mut().set_raised(raised);
        self.as_mut().set_border(border);
        self.as_mut().set_text(text);
        self.as_mut().set_dim(dim);
        self.as_mut().set_accent(accent);
        self.as_mut().set_accent_ink(accent_ink);
        self.as_mut().set_positive(positive);
        self.as_mut().set_window_opacity(l.window_opacity);
        self.as_mut().set_taskbar_opacity(l.taskbar_opacity);
        self.as_mut().set_dock_auto_hide(l.dock_auto_hide);
        self.as_mut().set_contrast(l.contrast);
        self.as_mut().set_text_scale(l.text_scale);
        self.as_mut().set_clock_24h(l.clock_24h);
        self.as_mut().set_clock_seconds(l.clock_seconds);
        self.as_mut().set_calendar_week_start(l.calendar_week_start);
        self.as_mut().set_calendar_second_timezone(QString::from(l.calendar_second_timezone.as_str()));
        self.as_mut().set_show_date(l.show_date);
        self.as_mut().set_show_battery_percent(l.show_battery_percent);
        self.as_mut().set_show_clipboard(l.show_clipboard);
        self.as_mut().set_tray_visibility(QString::from(l.tray_visibility.as_str()));
        self.as_mut().set_tray_order(QString::from(l.tray_order.as_str()));
        self.as_mut().set_do_not_disturb(l.do_not_disturb);
        self.as_mut().set_quiet_minutes(l.quiet_minutes);
        self.as_mut().set_icon_size(l.icon_size);
        self.as_mut().set_icon_theme(QString::from(l.icon_theme.as_str()));
    }

    fn quiet_for(self: Pin<&mut Self>, minutes: i32) {
        valkyrie_core::config::update(|s| s.quiet_for(minutes));
        self.reload();
    }

    fn toggle(self: Pin<&mut Self>, key: &QString) {
        match key.to_string().as_str() {
            "clock_24h" => valkyrie_core::config::update(|s| s.clock_24h = !s.clock_24h),
            "clock_seconds" => valkyrie_core::config::update(|s| s.clock_seconds = !s.clock_seconds),
            "dock_battery_percent" => {
                valkyrie_core::config::update(|s| s.dock_battery_percent = !s.dock_battery_percent)
            }
            "dock_clipboard" => {
                valkyrie_core::config::update(|s| s.dock_clipboard = !s.dock_clipboard)
            }
            "do_not_disturb" => {
                let fullscreen = odin::fullscreen_focused();
                valkyrie_core::config::update(|s| s.toggle_do_not_disturb(fullscreen));
            }
            other => eprintln!("no such setting to switch: {other}"),
        }
        self.reload();
    }
}

use cxx_qt::CxxQtType;

#[cfg(test)]
mod tests {
    #[test]
    fn colours_get_their_see_through_part_first() {
        assert_eq!(super::with_alpha("#0D0F14", 0.86), "#db0D0F14");
        assert_eq!(super::with_alpha("#ff88C0D0", 1.0), "#ff88C0D0");
        assert_eq!(super::with_alpha("#000000", 0.0), "#00000000");
    }
}
