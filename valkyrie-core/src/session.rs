//! Keyboard, mouse, touchpad, pointer, animation and idle choices.
//!
//! They live in `~/.config/valkyrie/session.conf`, which Odin reads (its `prefs.rs` has the
//! same keys, defaults and limits). Saving here tells Odin to read it again.

use std::{fs, io, path::Path};

use crate::{config, odin};

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Empty keeps the system's keyboard layout. Several are written "us,de".
    pub layout: String,
    pub variant: String,
    pub options: String,
    pub repeat_delay: i32,
    pub repeat_rate: i32,
    pub tap_to_click: bool,
    pub natural_touchpad: bool,
    pub natural_mouse: bool,
    pub disable_while_typing: bool,
    /// Ignore a quick repeat of the same physical key after it was released.
    pub bounce_keys: bool,
    pub touchpad_gestures: bool,
    pub left_handed: bool,
    pub pointer_speed: i32,
    pub flat_acceleration: bool,
    pub pointer_size: u32,
    pub animations: bool,
    pub lock_after: u32,
    pub suspend_after: u32,
    pub lock_before_suspend: bool,
    /// Show the current MPRIS track on the lock screen. Off by default for privacy.
    pub lock_media_card: bool,
}

impl Default for Session {
    fn default() -> Self {
        Session {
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
            lock_media_card: false,
        }
    }
}

impl Session {
    pub fn parse(text: &str) -> Session {
        let mut session = Session::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            let number = value.parse::<i32>().ok();
            let seconds = value.parse::<u32>().ok();
            match key.trim() {
                "layout" => session.layout = value.into(),
                "variant" => session.variant = value.into(),
                "options" => session.options = value.into(),
                "repeat_delay" => session.repeat_delay = number.map_or(500, |v| v.clamp(150, 2000)),
                "repeat_rate" => session.repeat_rate = number.map_or(25, |v| v.clamp(0, 100)),
                "tap_to_click" => session.tap_to_click = value != "false",
                "natural_touchpad" => session.natural_touchpad = value != "false",
                "touchpad_gestures" => session.touchpad_gestures = value != "false",
                "natural_mouse" => session.natural_mouse = value == "true",
                "disable_while_typing" => session.disable_while_typing = value != "false",
                "bounce_keys" => session.bounce_keys = value == "true",
                "left_handed" => session.left_handed = value == "true",
                "pointer_speed" => session.pointer_speed = number.map_or(0, |v| v.clamp(-100, 100)),
                "flat_acceleration" => session.flat_acceleration = value == "true",
                "pointer_size" => session.pointer_size = seconds.map_or(1, |v| v.clamp(1, 3)),
                "animations" => session.animations = value != "false",
                "lock_after" => session.lock_after = seconds.unwrap_or(0),
                "suspend_after" => session.suspend_after = seconds.unwrap_or(0),
                "lock_before_suspend" => session.lock_before_suspend = value == "true",
                "lock_media_card" => session.lock_media_card = value == "true",
                _ => {}
            }
        }
        session
    }

    pub fn serialize(&self) -> String {
        format!(
            "layout={}\nvariant={}\noptions={}\nrepeat_delay={}\nrepeat_rate={}\ntap_to_click={}\n\
             natural_touchpad={}\nnatural_mouse={}\ndisable_while_typing={}\nbounce_keys={}\nleft_handed={}\n\
             pointer_speed={}\nflat_acceleration={}\npointer_size={}\nanimations={}\n\
             lock_after={}\nsuspend_after={}\nlock_before_suspend={}\ntouchpad_gestures={}\nlock_media_card={}\n",
            self.layout,
            self.variant,
            self.options,
            self.repeat_delay,
            self.repeat_rate,
            self.tap_to_click,
            self.natural_touchpad,
            self.natural_mouse,
            self.disable_while_typing,
            self.bounce_keys,
            self.left_handed,
            self.pointer_speed,
            self.flat_acceleration,
            self.pointer_size,
            self.animations,
            self.lock_after,
            self.suspend_after,
            self.lock_before_suspend,
            self.touchpad_gestures,
            self.lock_media_card,
        )
    }

    pub fn load() -> Session {
        Session::parse(&fs::read_to_string(config::directory().join("session.conf")).unwrap_or_default())
    }

    fn save_in(&self, directory: &Path) -> io::Result<()> {
        fs::create_dir_all(directory)?;
        let temporary = directory.join("session.conf.tmp");
        fs::write(&temporary, self.serialize())?;
        fs::rename(temporary, directory.join("session.conf"))
    }
}

/// Load, change, save, and have Odin take it up at once.
pub fn update(change: impl FnOnce(&mut Session)) {
    let mut session = Session::load();
    change(&mut session);
    match session.save_in(&config::directory()) {
        Ok(()) => odin::reload(),
        Err(e) => eprintln!("could not save settings: {e}"),
    }
}

/// A keyboard layout, or a variant of one, as the system's XKB list names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub code: String,
    /// Empty for the plain layout.
    pub variant: String,
    pub name: String,
}

/// Reads XKB's `base.lst`: every layout, each followed by its variants, sorted by name.
pub fn parse_layouts(text: &str) -> Vec<Layout> {
    let mut section = "";
    let mut layouts = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix('!') {
            section = name.trim();
            continue;
        }
        let Some((code, rest)) = line.trim().split_once(char::is_whitespace) else { continue };
        let rest = rest.trim();
        match section {
            "layout" if code != "custom" => {
                layouts.push(Layout { code: code.into(), variant: String::new(), name: rest.into() })
            }
            // Variant lines read "dvorak  us: English (Dvorak)".
            "variant" => {
                if let Some((layout, name)) = rest.split_once(':') {
                    layouts.push(Layout { code: layout.trim().into(), variant: code.into(), name: name.trim().into() });
                }
            }
            _ => {}
        }
    }
    layouts.sort_by_key(|l| l.name.to_lowercase());
    layouts
}

pub fn layouts() -> Vec<Layout> {
    parse_layouts(&fs::read_to_string("/usr/share/X11/xkb/rules/base.lst").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_is_read_back() {
        let session = Session {
            layout: "us,de".into(),
            variant: ",neo".into(),
            options: "grp:alt_shift_toggle,caps:escape".into(),
            repeat_delay: 300,
            repeat_rate: 40,
            tap_to_click: false,
            natural_touchpad: false,
            natural_mouse: true,
            disable_while_typing: false,
            bounce_keys: true,
            touchpad_gestures: false,
            left_handed: true,
            pointer_speed: -50,
            flat_acceleration: true,
            pointer_size: 3,
            animations: false,
            lock_after: 300,
            suspend_after: 900,
            lock_before_suspend: true,
            lock_media_card: true,
        };
        assert_eq!(Session::parse(&session.serialize()), session);
        assert_eq!(Session::parse(""), Session::default());
    }

    #[test]
    fn layouts_and_their_variants() {
        let text = "! model\n  pc104  Generic\n! layout\n  us   English (US)\n  de   German\n  custom  A user layout\n\
                    ! variant\n  dvorak   us: English (Dvorak)\n! option\n  grp  Switching\n";
        let found = parse_layouts(text);
        let names: Vec<&str> = found.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["English (Dvorak)", "English (US)", "German"]);
        assert_eq!((found[0].code.as_str(), found[0].variant.as_str()), ("us", "dvorak"));
    }
}
