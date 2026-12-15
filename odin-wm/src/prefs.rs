//! Keyboard, mouse, touchpad, pointer, animation and idle choices.
//!
//! Settings writes them to `~/.config/valkyrie/session.conf`; Odin reads the file when it
//! starts and again on the `reload` command.

use std::path::PathBuf;

use smithay::reexports::input::{AccelProfile, Device};

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// Empty keeps the system's keyboard layout.
    pub layout: String,
    pub variant: String,
    pub options: String,
    /// Milliseconds before a held key repeats, then repeats per second.
    pub repeat_delay: i32,
    pub repeat_rate: i32,
    pub tap_to_click: bool,
    pub natural_touchpad: bool,
    pub natural_mouse: bool,
    pub disable_while_typing: bool,
    pub bounce_keys: bool,
    /// Three-finger swipes switch workspaces and open the overview.
    pub touchpad_gestures: bool,
    pub left_handed: bool,
    /// -100 (slow) to 100 (fast).
    pub pointer_speed: i32,
    /// Move the pointer the same distance however fast the mouse moves.
    pub flat_acceleration: bool,
    /// 1, 2 or 3 times the normal size.
    pub pointer_size: u32,
    pub animations: bool,
    /// Seconds without input before locking or sleeping; 0 never does.
    pub lock_after: u32,
    pub suspend_after: u32,
    pub lock_before_suspend: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            layout: String::new(),
            variant: String::new(),
            options: String::new(),
            repeat_delay: 500,
            repeat_rate: 25,
            tap_to_click: true,
            natural_touchpad: true,
            natural_mouse: false,
            disable_while_typing: true,
            bounce_keys: false,
            touchpad_gestures: true,
            left_handed: false,
            pointer_speed: 0,
            flat_acceleration: false,
            pointer_size: 1,
            animations: true,
            lock_after: 0,
            suspend_after: 0,
            lock_before_suspend: false,
        }
    }
}

/// Layout names are short lists of letters, digits and a little punctuation.
fn word(value: &str) -> String {
    let fine = value.len() <= 120 && value.chars().all(|c| c.is_ascii_alphanumeric() || "_-,:+()".contains(c));
    if fine {
        value.to_string()
    } else {
        String::new()
    }
}

impl Prefs {
    pub fn parse(text: &str) -> Prefs {
        let mut prefs = Prefs::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            let number = value.parse::<i32>().ok();
            let seconds = value.parse::<u32>().ok();
            match key.trim() {
                "layout" => prefs.layout = word(value),
                "variant" => prefs.variant = word(value),
                "options" => prefs.options = word(value),
                "repeat_delay" => prefs.repeat_delay = number.map_or(500, |v| v.clamp(150, 2000)),
                "repeat_rate" => prefs.repeat_rate = number.map_or(25, |v| v.clamp(0, 100)),
                "tap_to_click" => prefs.tap_to_click = value != "false",
                "natural_touchpad" => prefs.natural_touchpad = value != "false",
                "natural_mouse" => prefs.natural_mouse = value == "true",
                "disable_while_typing" => prefs.disable_while_typing = value != "false",
                "bounce_keys" => prefs.bounce_keys = value == "true",
                "touchpad_gestures" => prefs.touchpad_gestures = value != "false",
                "left_handed" => prefs.left_handed = value == "true",
                "pointer_speed" => prefs.pointer_speed = number.map_or(0, |v| v.clamp(-100, 100)),
                "flat_acceleration" => prefs.flat_acceleration = value == "true",
                "pointer_size" => prefs.pointer_size = seconds.map_or(1, |v| v.clamp(1, 3)),
                "animations" => prefs.animations = value != "false",
                "lock_after" => prefs.lock_after = seconds.unwrap_or(0),
                "suspend_after" => prefs.suspend_after = seconds.unwrap_or(0),
                "lock_before_suspend" => prefs.lock_before_suspend = value == "true",
                _ => {}
            }
        }
        prefs
    }

    pub fn load() -> Prefs {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")));
        let text = base.and_then(|base| std::fs::read_to_string(base.join("valkyrie/session.conf")).ok());
        Prefs::parse(&text.unwrap_or_default())
    }

    /// Set up one mouse or touchpad. Options a device does not have are skipped.
    pub fn apply_to(&self, device: &mut Device) {
        let touchpad = device.config_tap_finger_count() > 0;
        let mut results = Vec::new();
        if touchpad {
            results.push(device.config_tap_set_enabled(self.tap_to_click));
            results.push(device.config_tap_set_drag_enabled(self.tap_to_click));
        }
        if device.config_scroll_has_natural_scroll() {
            let natural = if touchpad { self.natural_touchpad } else { self.natural_mouse };
            results.push(device.config_scroll_set_natural_scroll_enabled(natural));
        }
        if device.config_dwt_is_available() {
            results.push(device.config_dwt_set_enabled(self.disable_while_typing));
        }
        if device.config_left_handed_is_available() {
            results.push(device.config_left_handed_set(self.left_handed));
        }
        if device.config_accel_is_available() {
            results.push(device.config_accel_set_speed(f64::from(self.pointer_speed) / 100.0));
            let profile = if self.flat_acceleration { AccelProfile::Flat } else { AccelProfile::Adaptive };
            // Not every device offers both; its own default then stays.
            let _ = device.config_accel_set_profile(profile);
        }
        for error in results.into_iter().filter_map(Result::err) {
            tracing::warn!("could not set up {}: {error:?}", device.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_sensible_and_ignores_the_rest() {
        assert_eq!(Prefs::parse(""), Prefs::default());
        let prefs = Prefs::parse(
            "layout=us,de\nvariant=,neo\nrepeat_delay=5\npointer_speed=900\npointer_size=9\n\
             tap_to_click=false\ntouchpad_gestures=false\nlock_after=300\noptions=grp:alt_shift_toggle\njunk=1",
        );
        assert_eq!((prefs.layout.as_str(), prefs.variant.as_str()), ("us,de", ",neo"));
        assert_eq!((prefs.repeat_delay, prefs.pointer_speed, prefs.pointer_size), (150, 100, 3));
        assert!(!prefs.tap_to_click && !prefs.touchpad_gestures);
        assert!(Prefs::default().touchpad_gestures);
        assert_eq!(prefs.lock_after, 300);
        assert_eq!(prefs.options, "grp:alt_shift_toggle");
        assert_eq!(Prefs::parse("layout=us\"; rm -rf").layout, "");
    }
}
