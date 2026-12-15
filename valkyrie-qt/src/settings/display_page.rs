//! Settings > Display. Odin does the work; this page asks it and shows what it says.

use std::{cell::RefCell, fs, time::Duration};

use serde_json::{json, Value};
use valkyrie_core::{
    displays::{self, Displays, Screen},
    i18n::tr,
    odin, run,
};

use super::ui::{button, choice, every, later, notify, refresh, set_pinned, toggle, value, Control, Ui};

const BLANK: [(&str, u32); 8] = [
    ("Never", 0),
    ("After 1 minute", 60),
    ("After 2 minutes", 120),
    ("After 5 minutes", 300),
    ("After 10 minutes", 600),
    ("After 15 minutes", 900),
    ("After 30 minutes", 1800),
    ("After 1 hour", 3600),
];

const PLACES: [(&str, &str); 4] =
    [("Right of the main screen", "right"), ("Left of the main screen", "left"), ("Above it", "above"), ("Below it", "below")];

const WHITES: [(&str, u32); 6] = [
    ("100 nits (dim room)", 100),
    ("150 nits", 150),
    ("203 nits (standard)", 203),
    ("250 nits", 250),
    ("300 nits", 300),
    ("400 nits (bright room)", 400),
];

thread_local! {
    /// The screen whose settings are shown.
    static SELECTED: RefCell<String> = RefCell::default();
}

fn for_screen(name: &str, key: &str, value: &str) {
    odin::display(&format!("output {name} {key} {value}"));
}

fn names(list: &[(&str, impl Copy)]) -> Vec<String> {
    list.iter().map(|l| tr(l.0)).collect()
}

/// Where each screen sits, for the Plasma-style top numbered tab strip + draggable arrangement canvas.
fn map(displays: &Displays, selected: &str) -> Value {
    const BADGE_COLORS: [&str; 4] = ["#88C0D0", "#B48EAD", "#D08770", "#A3BE8C"];
    let shown: Vec<(&Screen, (i32, i32), usize)> = displays
        .screens
        .iter()
        .enumerate()
        .filter(|(_, s)| s.on)
        .map(|(idx, s)| {
            let (mut w, mut h) = (s.mode.width, s.mode.height);
            if s.rotate % 180 != 0 {
                std::mem::swap(&mut w, &mut h);
            }
            let scale = s.scale.max(100);
            (s, ((w * 100 / scale) as i32, (h * 100 / scale) as i32), idx)
        })
        .collect();
    let right = shown.iter().map(|(s, (w, _), _)| s.position.0 + w).max().unwrap_or(1).max(1);
    let bottom = shown.iter().map(|(s, (_, h), _)| s.position.1 + h).max().unwrap_or(1).max(1);
    let shrink = (540.0 / f64::from(right)).min(170.0 / f64::from(bottom)).min(0.14);
    let offset_x = (600.0 - f64::from(right) * shrink) / 2.0;
    let offset_y = (190.0 - f64::from(bottom) * shrink) / 2.0;
    let boxes = if displays.mirrored { 1.min(shown.len()) } else { shown.len() };
    let screens: Vec<Value> = shown
        .iter()
        .take(boxes)
        .map(|(screen, (width, height), idx)| {
            let label = if displays.mirrored {
                tr("Mirrored")
            } else {
                screen.title()
            };
            json!({
                "id": screen.name,
                "number": idx + 1,
                "badgeColor": BADGE_COLORS[idx % BADGE_COLORS.len()],
                "name": label,
                "res": format!("{} × {}", screen.mode.width, screen.mode.height),
                "primary": screen.name == displays.primary,
                "selected": screen.name == selected,
                "logicalX": screen.position.0,
                "logicalY": screen.position.1,
                "logicalW": *width,
                "logicalH": *height,
                "x": offset_x + f64::from(screen.position.0) * shrink,
                "y": offset_y + f64::from(screen.position.1) * shrink,
                "width": (f64::from(*width) * shrink).max(96.0),
                "height": (f64::from(*height) * shrink).max(58.0),
            })
        })
        .collect();
    let tabs: Vec<Value> = displays
        .screens
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            json!({
                "id": s.name,
                "number": idx + 1,
                "badgeColor": BADGE_COLORS[idx % BADGE_COLORS.len()],
                "name": s.title(),
                "selected": s.name == selected,
                "on": s.on,
            })
        })
        .collect();
    json!({
        "tabs": tabs,
        "screens": screens,
        "height": 200,
        "shrink": shrink,
        "offsetX": offset_x,
        "offsetY": offset_y,
        "draggable": !displays.mirrored && shown.len() > 1,
    })
}

fn screen_settings(page: &mut Ui, displays: &Displays, screen: &Screen) {
    let name = screen.name.clone();
    let several = displays.screens.len() > 1;
    page.section(&screen.title());

    if several {
        let only_one_on = displays.screens.iter().filter(|s| s.on).count() <= 1;
        let n = name.clone();
        let used = toggle(screen.on, move |on| for_screen(&n, "enabled", if on { "on" } else { "off" }));
        // The last screen cannot be switched off.
        page.row("Use this screen", used.enabled(!(screen.on && only_one_on)));
    }
    if !screen.on {
        return;
    }
    if several && !displays.mirrored {
        if screen.name == displays.primary {
            page.row("Main screen", value(&tr("Yes: the taskbar and new windows are here")));
        } else {
            let n = name.clone();
            page.row("Main screen", button("Make this the main screen", move || odin::display(&format!("primary {n}"))));
            let n = name.clone();
            let selected = PLACES.iter().position(|p| p.1 == screen.place).unwrap_or(0);
            page.row("Position", choice(&names(&PLACES), selected, move |i| for_screen(&n, "place", PLACES[i].1)));
        }
    }

    let sizes = screen.sizes();
    let size_names: Vec<String> = sizes
        .iter()
        .map(|(m, preferred)| if *preferred { format!("{}  ({})", m.size(), tr("recommended")) } else { m.size() })
        .collect();
    let selected = sizes.iter().position(|(m, _)| (m.width, m.height) == (screen.mode.width, screen.mode.height)).unwrap_or(0);
    let n = name.clone();
    // Keep the refresh rate as close as the new resolution allows.
    let rate = screen.mode.refresh;
    page.row("Resolution", choice(&size_names, selected, move |i| {
        let size = sizes[i].0;
        for_screen(&n, "mode", &format!("{}x{}@{rate}", size.width, size.height));
    }));

    let rates = screen.rates();
    let rate_names: Vec<String> = rates.iter().map(|m| m.rate()).collect();
    let selected = rates.iter().position(|m| m.refresh == screen.mode.refresh).unwrap_or(0);
    let n = name.clone();
    page.row("Refresh rate", choice(&rate_names, selected, move |i| for_screen(&n, "mode", &rates[i].code())));

    // A mirror takes the main screen's scale and orientation.
    if !displays.mirrored || screen.name == displays.primary {
        let scales = screen.scales();
        let scale_names: Vec<String> = scales.iter().map(|s| format!("{s}%")).collect();
        let selected = scales.iter().position(|s| *s == screen.scale).unwrap_or(0);
        let n = name.clone();
        page.row("Scale", choice(&scale_names, selected, move |i| for_screen(&n, "scale", &scales[i].to_string())));

        let n = name.clone();
        page.special("orientation", json!({ "current": screen.rotate }), move |v| {
            if let Some(deg) = v.as_u64().filter(|d| [0, 90, 180, 270].contains(d)) {
                for_screen(&n, "rotate", &deg.to_string());
            }
        });
    }

    match screen.vrr {
        Some(on) => {
            let n = name.clone();
            page.row("Adaptive sync (VRR)", toggle(on, move |on| for_screen(&n, "vrr", if on { "on" } else { "off" })));
        }
        None => page.row("Adaptive sync (VRR)", value(&tr("Not supported by this screen"))),
    }
    hdr(page, screen, displays.mirrored);
    if let Some(inches) = screen.inches() {
        page.row("Size", value(&format!("{inches:.1} {}", tr("inches"))));
    }
}

fn hdr(page: &mut Ui, screen: &Screen, mirrored: bool) {
    match screen.hdr {
        _ if mirrored => page.row("HDR (experimental)", value(&tr("Off while screens are mirrored"))),
        None => page.row("HDR (experimental)", value(&tr("Not supported by this screen or its connection"))),
        Some(on) => {
            let name = screen.name.clone();
            page.row("HDR (experimental)", toggle(on, move |on| for_screen(&name, "hdr", if on { "on" } else { "off" })));
            if on {
                let name = screen.name.clone();
                let selected = WHITES.iter().position(|w| w.1 == screen.white).unwrap_or(2);
                page.row("Brightness of ordinary content", choice(&names(&WHITES), selected, move |i| {
                    for_screen(&name, "white", &WHITES[i].1.to_string());
                }));
            }
            let peak = match screen.peak {
                0 => String::new(),
                nits => format!(" {} {nits} nits.", tr("This screen says it reaches")),
            };
            page.note(&format!(
                "{}{peak}",
                tr("The desktop is sent to the screen in HDR10. Programs cannot yet give Odin HDR pictures of their own, so games and videos do not gain extra range.")
            ));
        }
    }
}

fn probe_ddc_monitors() -> Vec<(u32, String, u32)> {
    let Some(text) = run::output("timeout", &["4", "ddcutil", "detect", "--brief"]) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut current_id: Option<u32> = None;
    let mut model = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Display ") {
            if let Some(id) = current_id.take() {
                found.push((id, model.clone()));
            }
            current_id = rest.trim().parse().ok();
            model.clear();
        } else if !line.starts_with(' ') && !line.starts_with('\t') && !trimmed.is_empty() {
            if let Some(id) = current_id.take() {
                found.push((id, model.clone()));
            }
            model.clear();
        } else if current_id.is_some() {
            if let Some(rest) = trimmed.strip_prefix("Monitor:") {
                model = rest.trim().to_string();
            }
        }
    }
    if let Some(id) = current_id {
        found.push((id, model));
    }
    found
        .into_iter()
        .filter_map(|(id, name)| {
            let raw = run::output("timeout", &["3", "ddcutil", "--display", &id.to_string(), "getvcp", "10", "--brief"])?;
            // Format: VCP 10 C <current> <max>
            let parts: Vec<&str> = raw.split_whitespace().collect();
            let cur: u32 = parts.get(3)?.parse().ok()?;
            let max: u32 = parts.get(4)?.parse().ok().filter(|m| *m > 0)?;
            let pct = ((u64::from(cur) * 100) / u64::from(max)).min(100) as u32;
            let label = if name.is_empty() { format!("External monitor {id}") } else { name };
            Some((id, label, pct))
        })
        .collect()
}

fn brightness(page: &mut Ui) {
    page.section("Brightness");
    // brightnessctl -m prints: name,class,current,percent%,max
    let level = fs::read_dir("/sys/class/backlight")
        .ok()
        .and_then(|mut devices| devices.next())
        .and_then(|_| run::output("brightnessctl", &["-m", "-c", "backlight"]))
        .and_then(|t| t.lines().next()?.split(',').nth(3)?.trim_end_matches('%').parse::<f64>().ok());
    if let Some(percent) = level {
        page.row("Built-in screen brightness", super::ui::scale(1.0, 100.0, percent, |level| {
            let _ = run::output("brightnessctl", &["-q", "-c", "backlight", "set", &format!("{}%", level.max(1))]);
        }));
    }
    if let Some(ddc_list) = later("ddc-monitors", probe_ddc_monitors) {
        static DDC_STATE: std::sync::OnceLock<std::sync::Arc<(std::sync::Mutex<Option<(String, i32)>>, std::sync::Condvar)>> =
            std::sync::OnceLock::new();
        for (id, label, pct) in &ddc_list {
            let disp = id.to_string();
            page.row(
                &format!("{} (DDC/CI)", label),
                super::ui::scale(0.0, 100.0, f64::from(*pct), move |val| {
                    let pair = DDC_STATE.get_or_init(|| {
                        let p = std::sync::Arc::new((
                            std::sync::Mutex::new(None::<(String, i32)>),
                            std::sync::Condvar::new(),
                        ));
                        let w = std::sync::Arc::clone(&p);
                        std::thread::spawn(move || loop {
                            let next = {
                                let mut g = w.0.lock().unwrap_or_else(|e| e.into_inner());
                                while g.is_none() {
                                    g = w.1.wait(g).unwrap_or_else(|e| e.into_inner());
                                }
                                g.take()
                            };
                            if let Some((d, v)) = next {
                                let _ = run::output("timeout", &["4", "ddcutil", "--display", &d, "setvcp", "10", &v.to_string()]);
                            }
                        });
                        p
                    });
                    if let Ok(mut g) = pair.0.lock() {
                        *g = Some((disp.clone(), val.clamp(0, 100)));
                        pair.1.notify_one();
                    }
                }),
            );
        }
        if level.is_none() && ddc_list.is_empty() {
            page.note("This screen's brightness cannot be set from the computer. Use the monitor's own buttons.");
        }
    } else if level.is_none() {
        page.note("Checking for hardware brightness (DDC/CI)…");
    }
}

/// Every half hour of the day, with `current` added if it falls between.
fn times(current: &str) -> (Vec<String>, usize) {
    let mut times: Vec<String> = (0..48).map(|i| format!("{:02}:{:02}", i / 2, (i % 2) * 30)).collect();
    if !times.iter().any(|t| t == current) {
        times.push(current.to_string());
        times.sort();
    }
    let selected = times.iter().position(|t| t == current).unwrap_or(0);
    (times, selected)
}

fn night_light(page: &mut Ui, displays: &Displays) {
    page.section("Night light");
    let kinds = ["off", "on", "scheduled"];
    let kind_names: Vec<String> = ["Off", "On", "On a schedule"].iter().map(|n| tr(n)).collect();
    let selected = kinds.iter().position(|k| *k == displays.night).unwrap_or(0);
    page.row("Warmer colours", choice(&kind_names, selected, move |i| odin::display(&format!("night {}", kinds[i]))));
    page.row("Warmth", super::ui::scale(0.0, 100.0, displays.warmth.into(), |v| odin::display(&format!("warmth {v}"))));

    if displays.night == "scheduled" {
        let (list, selected) = times(&displays.from);
        let (chosen, to) = (list.clone(), displays.to.clone());
        page.row("From", choice(&list, selected, move |i| odin::display(&format!("schedule {} {to}", chosen[i]))));
        let (list, selected) = times(&displays.to);
        let (chosen, from) = (list.clone(), displays.from.clone());
        page.row("Until", choice(&list, selected, move |i| odin::display(&format!("schedule {from} {}", chosen[i]))));
    }
    if !displays.night_ramp {
        page.note("This graphics device cannot adjust colour itself, so Odin lays an amber tint over the picture.");
    }
}

/// What decides whether the page has to be drawn again. The countdown and the warmth change
/// while the person is working with them, so they do not count.
fn outline(displays: &Displays) -> Displays {
    Displays { trial: displays.trial.map(|_| 0), warmth: 0, ..displays.clone() }
}

/// "Keep these settings?" above the page, however far down the change was made.
fn question(displays: &Displays, buttons: &[Control]) {
    set_pinned(displays.trial.map(|seconds| {
        (format!("{} {seconds} s.", tr("Keep these settings? Going back in")), buttons.to_vec())
    }));
}

/// Dedicated Night Light sub-page under Display & Monitor (Plasma-style).
pub fn night_light_page(page: &mut Ui) {
    let now = displays::read();
    let drawn = outline(&now);
    every(Duration::from_millis(350), move || {
        let latest = displays::read();
        if outline(&latest) != drawn {
            refresh();
        }
    });
    night_light(page, &now);
}

pub fn build(page: &mut Ui) {
    let now = displays::read();
    let buttons = vec![button("Go back", || odin::display("revert")), button("Keep", || odin::display("keep")).style("primary")];
    question(&now, &buttons);
    let drawn = outline(&now);
    every(Duration::from_millis(250), move || {
        let latest = displays::read();
        question(&latest, &buttons);
        if outline(&latest) != drawn {
            refresh();
        }
    });

    if now.screens.is_empty() {
        page.note("Odin has not reported any screens.");
        return;
    }
    let current = SELECTED.with(|s| {
        let mut s = s.borrow_mut();
        if !now.screens.iter().any(|screen| screen.name == *s) {
            *s = now.primary.clone();
        }
        s.clone()
    });

    // Plasma-style numbered monitor tab strip + interactive arrangement canvas
    let screen_summary: Vec<String> = now
        .screens
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{}: {} ({} × {})", i + 1, s.title(), s.mode.width, s.mode.height))
        .collect();
    let enabled_positions: Vec<(String, i32, i32)> = now
        .screens
        .iter()
        .filter(|s| s.on)
        .map(|s| (s.name.clone(), s.position.0, s.position.1))
        .collect();
    page.special("screens", map(&now, &current), move |v| {
        if v.get("identify").is_some() {
            let body = screen_summary.join("   ·   ");
            notify("Identify Screens", &body);
            return;
        }
        if let Some(mv) = v.get("move") {
            let id = mv.get("id").and_then(Value::as_str).unwrap_or_default();
            let x = mv.get("x").and_then(Value::as_i64);
            let y = mv.get("y").and_then(Value::as_i64);
            if !id.is_empty() {
                if let (Some(nx), Some(ny)) = (x, y) {
                    // Persist all enabled screens' positions so arrange_with_pos does not
                    // overlap non-dragged monitors using stale Place hints.
                    for (sname, sx, sy) in &enabled_positions {
                        if sname != id {
                            for_screen(sname, "pos", &format!("{sx},{sy}"));
                        }
                    }
                    for_screen(id, "pos", &format!("{nx},{ny}"));
                }
            }
            return;
        }
        if let Some(name) = v.as_str() {
            SELECTED.with(|s| *s.borrow_mut() = name.to_string());
            refresh();
        }
    });

    if now.screens.len() > 1 {
        if now.can_mirror {
            page.row("Replica of (mirror all screens)", toggle(now.mirrored, |on| {
                odin::display(&format!("mirror {}", if on { "on" } else { "off" }));
            }));
        } else if now.screens.iter().filter(|s| s.on).count() > 1 {
            page.note("These screens share no resolution, so they cannot mirror each other.");
        }
    }

    if let Some(screen) = now.screens.iter().find(|s| s.name == current) {
        screen_settings(page, &now, screen);
    }
    brightness(page);

    page.section("Power saving");
    let index = BLANK.iter().position(|b| b.1 == now.blank).unwrap_or(0);
    page.row("Turn the screens off", choice(&names(&BLANK), index, |i| odin::display(&format!("blank {}", BLANK[i].1))));
    page.note("HDR and colour profiles are not supported yet.");
    if !now.unused.is_empty() {
        page.note(&format!(
            "{} {} {}",
            tr("Not shown:"),
            now.unused.join(", "),
            tr("is plugged into the computer's second graphics card, which cannot drive screens yet. If the computer has another port, use that one.")
        ));
    }
}
