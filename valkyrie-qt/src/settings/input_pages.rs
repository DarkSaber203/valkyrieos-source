//! Keyboard, mouse and touchpad, and accessibility.

use valkyrie_core::{
    config::{self, Settings},
    i18n::tr,
    input_method,
    session::{self, Layout, Session},
    theme::THEMES,
};

use super::ui::{choice, entry, pick, refresh_page, scale, searchable, toggle, value, Ui};

const SWITCH_KEYS: [(&str, &str); 4] = [
    ("Alt + Shift", "grp:alt_shift_toggle"),
    ("Ctrl + Shift", "grp:ctrl_shift_toggle"),
    ("Caps Lock", "grp:caps_toggle"),
    ("Right Alt", "grp:toggle"),
];

const CAPS: [(&str, &str); 4] = [
    ("Caps Lock", ""),
    ("Another Escape", "caps:escape"),
    ("Another Ctrl", "ctrl:nocaps"),
    ("Does nothing", "caps:none"),
];

const COMPOSE: [(&str, &str); 6] = [
    ("Off", ""),
    ("Right Alt", "compose:ralt"),
    ("Menu", "compose:menu"),
    ("Caps Lock", "compose:caps"),
    ("Print Screen", "compose:prsc"),
    ("Pause", "compose:paus"),
];

const POINTER_SIZES: [(&str, u32); 3] = [("Normal", 1), ("Large", 2), ("Largest", 3)];

const TEXT_SIZES: [(&str, u32); 5] =
    [("Small", 90), ("Normal", 100), ("Large", 115), ("Larger", 130), ("Largest", 150)];

/// The chosen layouts as (code, variant) pairs. The first is the main one.
fn chosen(session: &Session) -> Vec<(String, String)> {
    let mut variants = session.variant.split(',');
    session
        .layout
        .split(',')
        .filter(|code| !code.is_empty())
        .map(|code| (code.to_string(), variants.next().unwrap_or_default().to_string()))
        .collect()
}

/// The options with the one from `group` replaced by `option` (or removed if empty).
fn with_option(options: &str, group: &[(&str, &str)], option: &str) -> String {
    let mut kept: Vec<&str> =
        options.split(',').filter(|o| !o.is_empty() && !group.iter().any(|g| g.1 == *o)).collect();
    if !option.is_empty() {
        kept.push(option);
    }
    kept.join(",")
}

/// A list of every layout, with a first entry for "none of them".
fn layout_list(none: &str, all: &[Layout], current: Option<&(String, String)>, set: impl Fn(Option<Layout>) + 'static) -> super::ui::Control {
    let mut names = vec![tr(none)];
    names.extend(all.iter().map(|l| l.name.clone()));
    let selected = current
        .and_then(|(code, variant)| all.iter().position(|l| l.code == *code && l.variant == *variant))
        .map_or(0, |at| at + 1);
    let all = all.to_vec();
    searchable(&names, selected, move |i| set(i.checked_sub(1).and_then(|at| all.get(at)).cloned()))
}

fn store_layouts(layouts: &[(String, String)]) {
    let codes: Vec<&str> = layouts.iter().map(|l| l.0.as_str()).collect();
    let variants: Vec<&str> = layouts.iter().map(|l| l.1.as_str()).collect();
    let variant = if variants.iter().all(|v| v.is_empty()) { String::new() } else { variants.join(",") };
    session::update(|s| {
        s.layout = codes.join(",");
        s.variant = variant;
    });
}

/// Switches for the Chinese, Japanese and Korean input methods.
fn typing_in_other_languages(page: &mut Ui) {
    page.section("Typing in other languages");
    let on = Settings::load().input_methods;
    for (id, name) in input_method::ENGINES {
        let available = input_method::installed(id);
        let switch = toggle(on.iter().any(|e| e == id), move |now| {
            config::update(|s| {
                s.input_methods.retain(|e| e != id);
                if now {
                    s.input_methods.push(id.into());
                }
            });
            let session = Session::load();
            input_method::apply(&session.layout, &session.variant, &Settings::load().input_methods);
        });
        let title = if available { tr(name) } else { format!("{} ({})", tr(name), tr("not installed")) };
        page.row(&title, switch.enabled(available));
    }
    page.note("Press Ctrl + Space to switch between English and the languages you turned on. A list of words to choose from appears beside the text.");
}

pub fn keyboard(page: &mut Ui) {
    let session = Session::load();
    let all = session::layouts();
    let layouts = chosen(&session);

    page.section("Layout");
    if all.is_empty() {
        page.note("The list of keyboard layouts (xkeyboard-config) was not found.");
    } else {
        let current = layouts.clone();
        let main = layout_list("System default", &all, layouts.first(), move |picked| {
            let mut next = current.clone();
            match picked {
                Some(l) if next.is_empty() => next.push((l.code, l.variant)),
                Some(l) => next[0] = (l.code, l.variant),
                None => next.clear(),
            }
            store_layouts(&next);
            refresh_page("keyboard");
        });
        page.row("Keyboard layout", main);

        if !layouts.is_empty() {
            let current = layouts.clone();
            let second = layout_list("None", &all, layouts.get(1), move |picked| {
                let mut next = vec![current[0].clone()];
                next.extend(picked.map(|l| (l.code, l.variant)));
                store_layouts(&next);
                // Two layouts are no use without a way to move between them.
                let options = Session::load().options;
                if next.len() > 1 && !SWITCH_KEYS.iter().any(|k| options.contains(k.1)) {
                    session::update(|s| s.options = with_option(&s.options, &SWITCH_KEYS, SWITCH_KEYS[0].1));
                }
                refresh_page("keyboard");
            });
            page.row("Second layout", second);
        }
        if layouts.len() > 1 {
            let current = SWITCH_KEYS.iter().map(|k| k.1).find(|o| session.options.contains(o)).unwrap_or(SWITCH_KEYS[0].1);
            page.row("Switch between them with", pick(&SWITCH_KEYS, current, |option| {
                session::update(|s| {
                    s.options = with_option(&s.options, &SWITCH_KEYS, option);
                    if option == "grp:toggle" {
                        s.options = with_option(&s.options, &[("Right Alt", "compose:ralt")], "");
                    }
                });
            }));
        }
    }
    let caps = CAPS.iter().map(|c| c.1).find(|o| !o.is_empty() && session.options.contains(o)).unwrap_or("");
    page.row("The Caps Lock key is", pick(&CAPS, caps, |option| {
        session::update(|s| {
            s.options = with_option(&s.options, &CAPS[1..], option);
            // A key cannot both produce Compose and keep its Caps Lock remapping.
            if !option.is_empty() {
                s.options = with_option(&s.options, &[("Caps Lock", "compose:caps")], "");
            }
        });
    }));
    let compose = COMPOSE
        .iter()
        .map(|entry| entry.1)
        .find(|option| !option.is_empty() && session.options.split(',').any(|saved| saved == *option))
        .unwrap_or("");
    page.row("Compose key", pick(&COMPOSE, compose, |option| {
        session::update(|s| {
            s.options = with_option(&s.options, &COMPOSE[1..], option);
            if option == "compose:caps" {
                s.options = with_option(&s.options, &CAPS[1..], "");
            } else if option == "compose:ralt" {
                s.options = with_option(&s.options, &SWITCH_KEYS, "");
            }
        });
    }));
    page.note("Use the Compose key to type accented letters and symbols as short key sequences.");

    page.section("Held keys");
    page.row("Wait before repeating (milliseconds)", scale(150.0, 1500.0, session.repeat_delay.into(), |v| {
        session::update(|s| s.repeat_delay = v);
    }));
    page.row("Repeats a second (0 is off)", scale(0.0, 60.0, session.repeat_rate.into(), |v| {
        session::update(|s| s.repeat_rate = v);
    }));
    page.row("Try the keyboard", entry(&tr("Type here to try it"), "", "", |_| {}));

    page.section("Shortcuts");
    for (keys, action) in [
        ("Super + Space", "Show all apps"),
        ("Super + Return", "Terminal"),
        ("Super + E", "Files"),
        ("Super + I", "Settings"),
        ("Super + Q", "Close window"),
        ("Super + F", "Maximize or restore"),
        ("Super + M", "Minimize"),
        ("Super + Tab", "Next window"),
        ("Super + Escape", "Power menu"),
        ("Super + L", "Lock the screen"),
        ("Super + H", "Performance overlay"),
        ("Super + Shift + F", "Fullscreen or restore"),
        ("Print", "Screenshot of everything"),
        ("Shift + Print, or Super + Shift + S", "Screenshot of an area"),
        ("Alt + Print", "Screenshot of the window in front"),
        ("Super + V", "What you copied lately"),
        ("Super + 1–4", "Go to that workspace"),
        ("Super + Shift + 1–4", "Send the front window to that workspace"),
        ("Super + Ctrl + Left or Right", "Previous or next workspace"),
        ("Super + W", "Overview of every workspace and window"),
        ("Super + Left or Right", "Snap the window to half the screen"),
        ("Super + Up or Down", "Maximize, or undo snap and minimize"),
        ("Drag to a screen edge or corner", "Snap the window (a preview shows first)"),
        ("Volume and brightness keys", "Change them, with a pop-up"),
        ("Super + drag", "Move (left button) or resize (right button)"),
        ("Ctrl + Alt + F1–F12", "Switch console"),
        ("Ctrl + Alt + Backspace", "Log out at once"),
    ] {
        page.row(action, value(&tr(keys)));
    }

    typing_in_other_languages(page);
}

fn pointer_size(page: &mut Ui, session: &Session) {
    page.row("Pointer size", pick(&POINTER_SIZES, session.pointer_size, |size| {
        session::update(|s| s.pointer_size = size);
    }));
}

pub fn mouse(page: &mut Ui) {
    let session = Session::load();
    page.section("Pointer");
    page.row("Pointer speed", scale(-100.0, 100.0, session.pointer_speed.into(), |v| {
        session::update(|s| s.pointer_speed = v);
    }));
    page.row("Same speed however fast you move (no acceleration)", toggle(session.flat_acceleration, |on| {
        session::update(|s| s.flat_acceleration = on);
    }));
    page.row("Left-handed buttons", toggle(session.left_handed, |on| session::update(|s| s.left_handed = on)));
    pointer_size(page, &session);

    page.section("Mouse");
    page.row("Natural scrolling (content follows the wheel)", toggle(session.natural_mouse, |on| {
        session::update(|s| s.natural_mouse = on);
    }));

    page.section("Touchpad");
    page.row("Tap to click (two fingers for right-click)", toggle(session.tap_to_click, |on| {
        session::update(|s| s.tap_to_click = on);
    }));
    page.row("Natural scrolling (content follows your fingers)", toggle(session.natural_touchpad, |on| {
        session::update(|s| s.natural_touchpad = on);
    }));
    page.row("Three-finger swipe (left or right: workspace, up: overview)", toggle(session.touchpad_gestures, |on| {
        session::update(|s| s.touchpad_gestures = on);
    }));
    page.row("Ignore the touchpad while typing", toggle(session.disable_while_typing, |on| {
        session::update(|s| s.disable_while_typing = on);
    }));
    page.note("Touchpad choices have no effect on a computer without a touchpad.");
}

pub fn accessibility(page: &mut Ui) {
    let session = Session::load();
    let settings = Settings::load();

    page.section("Seeing");
    page.row("Text size", pick(&TEXT_SIZES, settings.text_size, |size| config::update(|s| s.text_size = size)));
    pointer_size(page, &session);
    page.row("Reduce motion", toggle(!session.animations, |on| session::update(|s| s.animations = !on)));
    let high = settings.theme == "contrast";
    page.row("High contrast", toggle(high, move |on| {
        // Switching off goes back to the plain dark theme; Settings > Appearance picks another.
        config::update(|s| s.theme = if on { "contrast" } else { "dark" }.into());
        refresh_page("accessibility");
    }));
    let names: Vec<String> = THEMES.iter().map(|t| tr(t.name)).collect();
    let selected = THEMES.iter().position(|t| t.id == settings.theme).unwrap_or(0);
    page.row("Theme", choice(&names, selected, move |i| {
        if let Some(theme) = THEMES.get(i) {
            config::update(|s| s.theme = theme.id.into());
        }
    }));
    page.note("Text size changes Valkyrie's own apps and most others when they are next opened.");

    page.section("Reading aloud");
    page.row("Screen reader (Orca)", toggle(settings.screen_reader, |on| {
        config::update(|s| s.screen_reader = on);
        let _ = std::process::Command::new("valkyrie-accessibility").arg(if on { "on" } else { "off" }).spawn();
    }));
    page.note("Press Super + Alt + S to switch it on or off from anywhere. Orca's own settings open with Orca key + Space.");

    page.section("Hearing");
    page.row("Play system sounds", toggle(settings.sounds, |on| config::update(|s| s.sounds = on)));

    page.section("Typing and pointing");
    page.row("Wait before a held key repeats (milliseconds)", scale(150.0, 2000.0, session.repeat_delay.into(), |v| {
        session::update(|s| s.repeat_delay = v);
    }));
    page.row("Bounce keys", toggle(session.bounce_keys, |on| session::update(|s| s.bounce_keys = on)));
    page.note("Ignore a key if it is pressed again within 300 milliseconds of release.");
    page.row("Left-handed buttons", toggle(session.left_handed, |on| session::update(|s| s.left_handed = on)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_choice_from_each_group_of_options() {
        let options = with_option("caps:escape,grp:toggle", &SWITCH_KEYS, "grp:caps_toggle");
        assert_eq!(options, "caps:escape,grp:caps_toggle");
        assert_eq!(with_option(&options, &CAPS[1..], ""), "grp:caps_toggle");
        assert_eq!(with_option("compose:ralt,compose:menu,grp:alt_shift_toggle", &COMPOSE[1..], "compose:menu"), "grp:alt_shift_toggle,compose:menu");
        let session = Session { layout: "us,de".into(), variant: ",neo".into(), ..Session::default() };
        assert_eq!(chosen(&session), [("us".into(), String::new()), ("de".into(), "neo".into())]);
    }
}
