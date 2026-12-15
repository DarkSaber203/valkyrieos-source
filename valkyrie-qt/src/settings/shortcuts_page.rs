//! Keyboard shortcuts: see what Odin has in force and change it. Clicking a shortcut makes the
//! page listen for keys (QML catches them; Odin lets them through while `capture` is on).

use std::{cell::RefCell, time::Duration};

use serde_json::{json, Value};
use valkyrie_core::{
    i18n::tr,
    shortcuts::{self, Shortcut},
};

use super::ui::{every, refresh_page, value, Ui};

thread_local! {
    /// What went wrong with the last keys pressed, shown above the list.
    static STATUS: RefCell<String> = RefCell::default();
}

/// Qt's modifier bits.
const SHIFT: u64 = 0x0200_0000;
const CONTROL: u64 = 0x0400_0000;
const ALT: u64 = 0x0800_0000;
const META: u64 = 0x1000_0000;

/// A key as Qt numbers it, in the names `shortcuts::combo_from` reads ("Return", "a", "F5").
/// `None` for a modifier on its own, which is not a key to choose.
pub fn key_name(key: u64) -> Option<String> {
    let name = match key {
        0x30..=0x39 => char::from(key as u8).to_string(),
        0x41..=0x5a => char::from(key as u8).to_ascii_lowercase().to_string(),
        0x20 => "space".into(),
        0x2d | 0x5f => "minus".into(),
        0x3d | 0x2b => "equal".into(),
        0x2c | 0x3c => "comma".into(),
        0x2e | 0x3e => "period".into(),
        0x2f | 0x3f => "slash".into(),
        0x3b | 0x3a => "semicolon".into(),
        0x60 | 0x7e => "grave".into(),
        // With Shift held Qt reports the symbol over the digit (on a US layout).
        0x21 => "1".into(),
        0x40 => "2".into(),
        0x23 => "3".into(),
        0x24 => "4".into(),
        0x25 => "5".into(),
        0x5e => "6".into(),
        0x26 => "7".into(),
        0x2a => "8".into(),
        0x28 => "9".into(),
        0x29 => "0".into(),
        0x0100_0000 => "Escape".into(),
        0x0100_0001 | 0x0100_0002 => "Tab".into(),
        0x0100_0003 => "BackSpace".into(),
        0x0100_0004 | 0x0100_0005 => "Return".into(),
        0x0100_0007 => "Delete".into(),
        0x0100_0010 => "Home".into(),
        0x0100_0011 => "End".into(),
        0x0100_0012 => "Left".into(),
        0x0100_0013 => "Up".into(),
        0x0100_0014 => "Right".into(),
        0x0100_0015 => "Down".into(),
        0x0100_0016 => "Page_Up".into(),
        0x0100_0017 => "Page_Down".into(),
        0x0100_0030..=0x0100_003b => format!("F{}", key - 0x0100_0030 + 1),
        // Shift, Control, Meta, Alt, Caps Lock, Num Lock, Super, Hyper, AltGr and the like.
        0x0100_0020..=0x0100_0026 | 0x0100_0053..=0x0100_0057 | 0x0100_1103 => return None,
        _ => "unknown".into(),
    };
    Some(name)
}

/// What the keys pressed do: `Ok(None)` while only modifiers are held, `Ok(Some(combo))` to
/// set, `Err(why)` when they cannot be used.
pub fn chosen(key: u64, modifiers: u64) -> Result<Option<String>, &'static str> {
    let Some(name) = key_name(key) else { return Ok(None) };
    let (logo, ctrl, alt, shift) = (modifiers & META != 0, modifiers & CONTROL != 0, modifiers & ALT != 0, modifiers & SHIFT != 0);
    if !(logo || ctrl || alt || shift) && name == "BackSpace" {
        return Ok(Some("none".into()));
    }
    shortcuts::combo_from(&name, logo, ctrl, alt, shift).map(Some)
}

/// Draw the page again once Odin has written the new list, which it does a moment after it hears
/// about the change. Gives up after about three seconds.
fn again(before: Vec<Shortcut>) {
    let tries = std::rc::Rc::new(std::cell::Cell::new(0));
    every(Duration::from_millis(250), move || {
        tries.set(tries.get() + 1);
        if shortcuts::listing() != before || tries.get() == 12 {
            refresh_page("shortcuts");
        }
    });
}

fn act(list: &[Shortcut], v: &Value) {
    if let Some(on) = v.get("capture").and_then(Value::as_bool) {
        shortcuts::capture(on);
        if on {
            STATUS.with(|s| s.borrow_mut().clear());
        }
        return;
    }
    if let Some(id) = v.get("reset").and_then(Value::as_str) {
        if let Some(shortcut) = list.iter().find(|s| s.id == id) {
            shortcuts::set(shortcut, None);
            again(list.to_vec());
        }
        return;
    }
    let (Some(id), Some(key), Some(modifiers)) = (
        v.get("id").and_then(Value::as_str),
        v.get("key").and_then(Value::as_u64),
        v.get("modifiers").and_then(Value::as_u64),
    ) else {
        return;
    };
    let Some(shortcut) = list.iter().find(|s| s.id == id) else { return };
    let status = match chosen(key, modifiers) {
        Ok(None) => return,
        Err(why) => tr(why),
        Ok(Some(combo)) => match shortcuts::used_by(list, id, &combo) {
            Some(other) if combo != "none" => {
                format!("{} {} {}", shortcuts::pretty(&combo), tr("is already used for"), tr(&other.label))
            }
            _ => {
                shortcuts::set(shortcut, Some(&combo));
                shortcuts::capture(false);
                STATUS.with(|s| s.borrow_mut().clear());
                // Drawn again by `again` once Odin has the new list: drawing now would stop it.
                again(list.to_vec());
                return;
            }
        },
    };
    shortcuts::capture(false);
    STATUS.with(|s| *s.borrow_mut() = status);
    refresh_page("shortcuts");
}

pub fn build(page: &mut Ui) {
    let list = shortcuts::listing();
    page.section("Shortcuts");
    if list.is_empty() {
        page.note("Odin has not reported its shortcuts. They appear here while Odin is running.");
        return;
    }
    page.note("Click a shortcut, then press the new keys. Esc cancels and Backspace turns it off. Use Super, Ctrl or Alt with it.");
    let shown: Vec<Value> = list
        .iter()
        .map(|s| json!({ "id": s.id, "label": tr(&s.label), "keys": tr(&shortcuts::pretty(&s.combo)), "changed": s.combo != s.default }))
        .collect();
    let status = STATUS.with(|s| s.borrow().clone());
    let data = json!({ "list": shown, "status": status, "waiting": tr("Press the new keys…"), "reset": tr("Reset") });
    page.special("shortcuts", data, move |v| act(&list, v));

    page.section("Fixed");
    for (what, keys) in [
        ("Workspace 1 to 4", "Super + 1 … 4"),
        ("Send the window to workspace 1 to 4", "Super + Shift + 1 … 4"),
        ("Previous or next workspace", "Super + Ctrl + Left or Right"),
        ("Switch windows (hold Alt, press Tab to move on, Shift to go back)", "Alt + Tab"),
        ("Screenshot (screen, area, window)", "Print, Shift + Print, Alt + Print"),
        ("Quit Odin", "Ctrl + Alt + Backspace"),
        ("Move or resize a window", "Super + drag with the left or right button"),
    ] {
        page.row(what, value(&tr(keys)));
    }
    page.note("Volume, brightness and media keys always work, even when the screen is locked.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_keys_become_shortcuts() {
        assert_eq!(chosen(0x46, META | SHIFT), Ok(Some("super+shift+f".into())));
        assert_eq!(chosen(0x0100_0004, CONTROL | ALT), Ok(Some("ctrl+alt+return".into())));
        assert_eq!(chosen(0x0100_0034, META), Ok(Some("super+f5".into())));
        assert_eq!(chosen(0x0100_0016, ALT), Ok(Some("alt+pageup".into())));
        // Shift with 2 arrives as "@".
        assert_eq!(chosen(0x40, CONTROL | SHIFT), Ok(Some("ctrl+shift+2".into())));
        assert_eq!(chosen(0x0100_0003, 0), Ok(Some("none".into())));
        assert_eq!(chosen(0x0100_0022, META), Ok(None));
        assert!(chosen(0x46, 0).is_err());
        assert!(chosen(0x31, META).is_err());
    }
}
