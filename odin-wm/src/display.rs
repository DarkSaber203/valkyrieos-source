//! Display settings: what the user asked for, how it is saved, and the commands that change it.
//!
//! Settings sends commands over the control socket (see `ipc.rs`); the display code in `udev.rs`
//! carries them out. Changes that could leave a screen unreadable (resolution, scale, rotation,
//! switching a screen off, mirroring) are on trial: unless they are kept within
//! [`TRIAL`], Odin puts the old ones back by itself.

use smithay::utils::{Logical, Rectangle};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

pub const TRIAL: Duration = Duration::from_secs(15);

/// A resolution and refresh rate (in thousandths of a hertz).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeId {
    pub width: u16,
    pub height: u16,
    pub refresh: u32,
}

impl ModeId {
    pub fn parse(text: &str) -> Option<ModeId> {
        let (size, refresh) = text.split_once('@')?;
        let (width, height) = size.split_once('x')?;
        Some(ModeId { width: width.parse().ok()?, height: height.parse().ok()?, refresh: refresh.parse().ok()? })
    }

    pub fn text(self) -> String {
        format!("{}x{}@{}", self.width, self.height, self.refresh)
    }
}

/// Where a screen sits next to the primary one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Place {
    Left,
    #[default]
    Right,
    Above,
    Below,
}

impl Place {
    fn parse(text: &str) -> Option<Place> {
        [Place::Left, Place::Right, Place::Above, Place::Below].into_iter().find(|p| p.text() == text)
    }

    pub fn text(self) -> &'static str {
        match self {
            Place::Left => "left",
            Place::Right => "right",
            Place::Above => "above",
            Place::Below => "below",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenPrefs {
    pub enabled: bool,
    /// None: whatever the screen prefers.
    pub mode: Option<ModeId>,
    /// Percent.
    pub scale: u32,
    /// Degrees clockwise.
    pub rotate: u16,
    pub vrr: bool,
    pub place: Place,
    /// Optional explicit (x, y) logical position from the arrangement canvas.
    pub pos: Option<(i32, i32)>,
    pub hdr: bool,
    /// Brightness of ordinary white while HDR is on, in nits.
    pub white: u32,
}

impl Default for ScreenPrefs {
    fn default() -> Self {
        ScreenPrefs { enabled: true, mode: None, scale: 100, rotate: 0, vrr: false, place: Place::Right, pos: None, hdr: false, white: crate::hdr::WHITE }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Night {
    #[default]
    Off,
    On,
    Scheduled,
}

impl Night {
    fn parse(text: &str) -> Option<Night> {
        [Night::Off, Night::On, Night::Scheduled].into_iter().find(|n| n.text() == text)
    }

    pub fn text(self) -> &'static str {
        match self {
            Night::Off => "off",
            Night::On => "on",
            Night::Scheduled => "scheduled",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// By connector name, such as "eDP-1".
    pub screens: BTreeMap<String, ScreenPrefs>,
    pub primary: Option<String>,
    pub mirror: bool,
    pub night: Night,
    /// 0 to 100.
    pub warmth: u32,
    /// Night light schedule, in minutes after midnight.
    pub from: u16,
    pub to: u16,
    /// Seconds without input before the screens turn off; 0 never.
    pub blank: u32,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            screens: BTreeMap::new(),
            primary: None,
            mirror: false,
            night: Night::Off,
            warmth: 50,
            from: 20 * 60,
            to: 7 * 60,
            blank: 0,
        }
    }
}

fn on_off(text: &str) -> Option<bool> {
    match text {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

pub fn switch(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn clock(text: &str) -> Option<u16> {
    let (hour, minute) = text.split_once(':')?;
    let (hour, minute): (u16, u16) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

pub fn clock_text(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// A connector name, as it appears in commands and the settings file.
fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Enabled(bool),
    Mode(ModeId),
    Scale(u32),
    Rotate(u16),
    Vrr(bool),
    Place(Place),
    Pos(i32, i32),
    Hdr(bool),
    White(u32),
}

fn parse_pos(value: &str) -> Option<(i32, i32)> {
    let (x, y) = value.split_once(',')?;
    let (x, y): (i32, i32) = (x.parse().ok()?, y.parse().ok()?);
    ((-16384..=16384).contains(&x) && (-16384..=16384).contains(&y)).then_some((x, y))
}

impl Change {
    fn parse(key: &str, value: &str) -> Option<Change> {
        Some(match key {
            "enabled" => Change::Enabled(on_off(value)?),
            "mode" => Change::Mode(ModeId::parse(value)?),
            "scale" => Change::Scale(value.parse().ok().filter(|s| (100..=300).contains(s))?),
            "rotate" => Change::Rotate(value.parse().ok().filter(|r| [0, 90, 180, 270].contains(r))?),
            "vrr" => Change::Vrr(on_off(value)?),
            "place" => Change::Place(Place::parse(value)?),
            "pos" => {
                let (x, y) = parse_pos(value)?;
                Change::Pos(x, y)
            }
            "hdr" => Change::Hdr(on_off(value)?),
            "white" => Change::White(value.parse().ok().filter(|w| (80..=500).contains(w))?),
            _ => return None,
        })
    }

    fn apply(&self, screen: &mut ScreenPrefs) {
        match *self {
            Change::Enabled(on) => screen.enabled = on,
            Change::Mode(mode) => screen.mode = Some(mode),
            Change::Scale(scale) => screen.scale = scale,
            Change::Rotate(rotate) => screen.rotate = rotate,
            Change::Vrr(on) => screen.vrr = on,
            Change::Place(place) => {
                screen.place = place;
                screen.pos = None;
            }
            Change::Pos(x, y) => screen.pos = Some((x, y)),
            Change::Hdr(on) => screen.hdr = on,
            Change::White(nits) => screen.white = nits,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Screen(String, Change),
    Primary(String),
    Mirror(bool),
    Night(Night),
    Warmth(u32),
    Schedule(u16, u16),
    Blank(u32),
    Keep,
    Revert,
}

impl Command {
    /// The words after `display` on the control socket.
    pub fn parse(line: &str) -> Option<Command> {
        let words: Vec<&str> = line.split_whitespace().collect();
        Some(match words.as_slice() {
            ["output", name, key, value] if valid_name(name) => {
                Command::Screen(name.to_string(), Change::parse(key, value)?)
            }
            ["primary", name] if valid_name(name) => Command::Primary(name.to_string()),
            ["mirror", value] => Command::Mirror(on_off(value)?),
            ["night", value] => Command::Night(Night::parse(value)?),
            ["warmth", value] => Command::Warmth(value.parse().ok().filter(|w| *w <= 100)?),
            ["schedule", from, to] => Command::Schedule(clock(from)?, clock(to)?),
            ["blank", value] => Command::Blank(value.parse().ok().filter(|s| *s == 0 || (30..=86400).contains(s))?),
            ["keep"] => Command::Keep,
            ["revert"] => Command::Revert,
            _ => return None,
        })
    }

    /// Whether getting this wrong could leave nothing readable on screen.
    fn risky(&self) -> bool {
        match self {
            Command::Screen(_, change) => !matches!(change, Change::Place(_) | Change::Pos(_, _) | Change::White(_)),
            Command::Mirror(_) => true,
            _ => false,
        }
    }
}

impl Prefs {
    pub fn screen(&self, name: &str) -> ScreenPrefs {
        self.screens.get(name).cloned().unwrap_or_default()
    }

    fn apply(&mut self, command: &Command) {
        match command {
            Command::Screen(name, change) => change.apply(self.screens.entry(name.clone()).or_default()),
            Command::Primary(name) => {
                self.primary = Some(name.clone());
                self.screens.entry(name.clone()).or_default().enabled = true;
            }
            Command::Mirror(on) => self.mirror = *on,
            Command::Night(night) => self.night = *night,
            Command::Warmth(warmth) => self.warmth = *warmth,
            Command::Schedule(from, to) => (self.from, self.to) = (*from, *to),
            Command::Blank(seconds) => self.blank = *seconds,
            Command::Keep | Command::Revert => {}
        }
    }

    pub fn night_active(&self, minutes: u16) -> bool {
        match self.night {
            Night::Off => false,
            Night::On => true,
            Night::Scheduled if self.from <= self.to => (self.from..self.to).contains(&minutes),
            // Past midnight.
            Night::Scheduled => minutes >= self.from || minutes < self.to,
        }
    }

    pub fn from_text(text: &str) -> Prefs {
        let mut prefs = Prefs::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "primary" if valid_name(value) => prefs.primary = Some(value.to_string()),
                "mirror" => prefs.mirror = value == "on",
                "night" => prefs.night = Night::parse(value).unwrap_or_default(),
                "warmth" => prefs.warmth = value.parse().map_or(50, |w: u32| w.min(100)),
                "from" => prefs.from = clock(value).unwrap_or(prefs.from),
                "to" => prefs.to = clock(value).unwrap_or(prefs.to),
                "blank" => prefs.blank = value.parse().unwrap_or(0),
                key => {
                    let Some(name) = key.strip_prefix("output.").filter(|n| valid_name(n)) else { continue };
                    let screen = prefs.screens.entry(name.to_string()).or_default();
                    for (key, value) in value.split_whitespace().filter_map(|w| w.split_once(':')) {
                        if let Some(change) = Change::parse(key, value) {
                            change.apply(screen);
                        }
                    }
                }
            }
        }
        prefs
    }

    pub fn to_text(&self) -> String {
        let mut text = String::from("# Written by Odin. Change these in Settings > Display.\n");
        if let Some(primary) = &self.primary {
            text += &format!("primary={primary}\n");
        }
        text += &format!(
            "mirror={}\nnight={}\nwarmth={}\nfrom={}\nto={}\nblank={}\n",
            switch(self.mirror),
            self.night.text(),
            self.warmth,
            clock_text(self.from),
            clock_text(self.to),
            self.blank
        );
        for (name, s) in &self.screens {
            let mode = s.mode.map_or(String::new(), |m| format!(" mode:{}", m.text()));
            let pos = s.pos.map_or(String::new(), |(x, y)| format!(" pos:{x},{y}"));
            text += &format!(
                "output.{name}=enabled:{}{mode} scale:{} rotate:{} vrr:{} place:{}{pos} hdr:{} white:{}\n",
                switch(s.enabled),
                s.scale,
                s.rotate,
                switch(s.vrr),
                s.place.text(),
                switch(s.hdr),
                s.white
            );
        }
        text
    }
}

fn config_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("valkyrie/displays.conf"))
}

fn save(prefs: &Prefs) {
    let Some(path) = config_file() else { return };
    let temporary = path.with_extension("tmp");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&temporary, prefs.to_text()))
        .and_then(|()| std::fs::rename(&temporary, &path));
    if let Err(e) = written {
        tracing::warn!("could not save the display settings: {e}");
    }
}

/// The settings in force, and the trial in progress if there is one.
#[derive(Default)]
pub struct Control {
    pub prefs: Prefs,
    /// What to go back to, and when.
    trial: Option<(Prefs, Instant)>,
    /// Set when the screens have to be set up again.
    pub changed: bool,
    /// Tests must not write to the real settings file.
    remember: bool,
}

impl Control {
    pub fn load() -> Control {
        let prefs = config_file()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map(|text| Prefs::from_text(&text))
            .unwrap_or_default();
        Control { prefs, trial: None, changed: false, remember: true }
    }

    pub fn run(&mut self, command: Command, now: Instant) {
        match command {
            Command::Keep => {
                if self.trial.take().is_some() && self.remember {
                    save(&self.prefs);
                }
            }
            Command::Revert => self.revert(),
            command if command.risky() => {
                let before = match self.trial.take() {
                    Some((before, _)) => before,
                    None => self.prefs.clone(),
                };
                self.prefs.apply(&command);
                if self.prefs != before {
                    self.trial = Some((before, now + TRIAL));
                }
                self.changed = true;
            }
            command => {
                self.prefs.apply(&command);
                // A harmless change is kept at once, without keeping what is still on trial.
                let kept = match &mut self.trial {
                    Some((before, _)) => {
                        before.apply(&command);
                        &*before
                    }
                    None => &self.prefs,
                };
                if self.remember {
                    save(kept);
                }
                self.changed |= matches!(command, Command::Primary(_) | Command::Screen(..));
            }
        }
    }

    pub fn revert(&mut self) {
        if let Some((before, _)) = self.trial.take() {
            self.prefs = before;
            self.changed = true;
        }
    }

    /// Put things back if nobody said to keep them.
    pub fn tick(&mut self, now: Instant) {
        if self.trial.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.revert();
        }
    }

    /// Whole seconds left to decide.
    pub fn seconds_left(&self, now: Instant) -> Option<u64> {
        self.trial.as_ref().map(|(_, until)| until.saturating_duration_since(now).as_secs_f64().ceil() as u64)
    }
}

/// Pick from a screen's modes: the one asked for, else the same size at the nearest rate, else
/// the preferred one.
pub fn pick_mode(modes: &[ModeId], wanted: Option<ModeId>, preferred: usize) -> usize {
    let Some(wanted) = wanted else { return preferred };
    modes
        .iter()
        .enumerate()
        .filter(|(_, m)| (m.width, m.height) == (wanted.width, wanted.height))
        .min_by_key(|(_, m)| m.refresh.abs_diff(wanted.refresh))
        .map_or(preferred, |(index, _)| index)
}

/// The resolution for mirroring: the largest every screen can show without going past any
/// screen's own (preferred) size. Monitors often list bigger ones they only scale down.
/// `screens` holds each screen's modes and the index of its preferred one.
pub fn common_size(screens: &[(&[ModeId], usize)]) -> Option<(u16, u16)> {
    let ((first, _), rest) = screens.split_first()?;
    let shared: Vec<(u16, u16)> = first
        .iter()
        .map(|m| (m.width, m.height))
        .filter(|size| rest.iter().all(|(modes, _)| modes.iter().any(|m| (m.width, m.height) == *size)))
        .collect();
    let native = |(w, h): &(u16, u16)| {
        screens.iter().all(|(modes, preferred)| *w <= modes[*preferred].width && *h <= modes[*preferred].height)
    };
    let area = |(w, h): &(u16, u16)| u32::from(*w) * u32::from(*h);
    let fitting = shared.iter().filter(|s| native(s)).max_by_key(|s| area(s));
    fitting.or_else(|| shared.iter().min_by_key(|s| area(s))).copied()
}

/// Where each screen goes. `screens` holds (size, place) with the primary first.
/// Screens on the same side of the primary line up outwards from it.
pub fn arrange(screens: &[((i32, i32), Place)]) -> Vec<(i32, i32)> {
    let Some(((width, height), _)) = screens.first().copied() else { return Vec::new() };
    let (mut left, mut right, mut up, mut down) = (0, width, 0, height);
    let mut positions = vec![(0, 0)];
    for ((w, h), place) in &screens[1..] {
        positions.push(match place {
            Place::Left => {
                left -= w;
                (left, 0)
            }
            Place::Right => {
                right += w;
                (right - w, 0)
            }
            Place::Above => {
                up -= h;
                (0, up)
            }
            Place::Below => {
                down += h;
                (0, down - h)
            }
        });
    }
    // Start at the origin.
    let x = positions.iter().map(|p| p.0).min().unwrap_or(0);
    let y = positions.iter().map(|p| p.1).min().unwrap_or(0);
    positions.into_iter().map(|p| (p.0 - x, p.1 - y)).collect()
}

/// Arrange screens honoring any explicit `(x, y)` coordinates from the arrangement canvas,
/// falling back to `Place` for screens without one, normalized so the top-left starts at `(0, 0)`.
pub fn arrange_with_pos(screens: &[((i32, i32), Place, Option<(i32, i32)>)]) -> Vec<(i32, i32)> {
    let base_in: Vec<((i32, i32), Place)> = screens.iter().map(|(sz, pl, _)| (*sz, *pl)).collect();
    let mut positions = arrange(&base_in);
    for (slot, (_, _, custom)) in positions.iter_mut().zip(screens) {
        if let Some(p) = custom {
            *slot = *p;
        }
    }
    let min_x = positions.iter().map(|p| p.0).min().unwrap_or(0);
    let min_y = positions.iter().map(|p| p.1).min().unwrap_or(0);
    positions.into_iter().map(|(x, y)| (x - min_x, y - min_y)).collect()
}

/// Colour ramps that take the blue out of the picture. 0 leaves it alone; 100 is candlelight warm.
pub fn warm_ramps(warmth: u32, length: usize) -> [Vec<u16>; 3] {
    let [r, g, b] = warm_factors(warmth);
    [r, g, b].map(|factor| {
        (0..length)
            .map(|i| (i as f64 / (length.max(2) - 1) as f64 * factor * 65535.0).round() as u16)
            .collect()
    })
}

/// How much of red, green and blue is left at this warmth.
pub fn warm_factors(warmth: u32) -> [f64; 3] {
    // Colour temperature from daylight (6500 K) down to 2700 K.
    let kelvin = 6500.0 - f64::from(warmth.min(100)) * 38.0;
    let green = |k: f64| (0.390_081_58 * (k / 100.0).ln() - 0.631_841_44).clamp(0.0, 1.0);
    let blue = |k: f64| (0.543_206_79 * (k / 100.0 - 10.0).ln() - 1.196_254_09).clamp(0.0, 1.0);
    [1.0, green(kelvin) / green(6500.0), blue(kelvin) / blue(6500.0)]
}

/// Minutes after midnight, local time.
pub fn minutes_now() -> u16 {
    // SAFETY: time() accepts a null pointer, and localtime_r fills the struct we own.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut local).is_null() {
            return 0;
        }
        (local.tm_hour * 60 + local.tm_min) as u16
    }
}

/// Move a window wholly inside `area`, shrinking it if the area is smaller than it is.
pub fn fit(window: Rectangle<i32, Logical>, area: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    let (w, h) = (window.size.w.min(area.size.w), window.size.h.min(area.size.h));
    let x = window.loc.x.min(area.loc.x + area.size.w - w).max(area.loc.x);
    let y = window.loc.y.min(area.loc.y + area.size.h - h).max(area.loc.y);
    Rectangle::new((x, y).into(), (w, h).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(line: &str) -> Command {
        Command::parse(line).unwrap_or_else(|| panic!("{line}"))
    }

    #[test]
    fn reads_commands_and_refuses_nonsense() {
        assert_eq!(
            command("output eDP-1 mode 1920x1080@60000"),
            Command::Screen("eDP-1".into(), Change::Mode(ModeId { width: 1920, height: 1080, refresh: 60000 }))
        );
        assert_eq!(command("schedule 21:30 06:00"), Command::Schedule(21 * 60 + 30, 6 * 60));
        for bad in [
            "output eDP-1 scale 5000",
            "output eDP-1 rotate 45",
            "output ../x enabled on",
            "output a=b enabled on",
            "blank 1",
            "warmth 101",
            "schedule 25:00 06:00",
            "format disk",
        ] {
            assert_eq!(Command::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn settings_survive_saving() {
        let mut prefs = Prefs::default();
        for line in [
            "output eDP-1 mode 2560x1440@143912",
            "output eDP-1 scale 125",
            "output HDMI-A-1 enabled off",
            "output HDMI-A-1 rotate 270",
            "output HDMI-A-1 place above",
            "primary eDP-1",
            "mirror on",
            "night scheduled",
            "warmth 70",
            "schedule 22:15 05:45",
            "blank 600",
        ] {
            prefs.apply(&command(line));
        }
        assert_eq!(Prefs::from_text(&prefs.to_text()), prefs);
        assert_eq!(Prefs::from_text("junk\nwarmth=9000\noutput.=x\n").warmth, 100);
    }

    #[test]
    fn a_risky_change_goes_back_unless_kept() {
        let start = Instant::now();
        let mut control = Control::default();
        control.run(command("output eDP-1 scale 200"), start);
        assert_eq!(control.prefs.screen("eDP-1").scale, 200);
        assert_eq!(control.seconds_left(start), Some(15));
        // A harmless change in the meantime stays either way.
        control.run(command("warmth 80"), start);
        control.tick(start + Duration::from_secs(14));
        assert_eq!(control.prefs.screen("eDP-1").scale, 200);
        control.tick(start + TRIAL);
        assert_eq!(control.prefs.screen("eDP-1").scale, 100);
        assert_eq!(control.prefs.warmth, 80);

        control.run(command("output eDP-1 rotate 90"), start);
        control.run(command("keep"), start);
        control.tick(start + TRIAL * 2);
        assert_eq!(control.prefs.screen("eDP-1").rotate, 90);

        // Two changes in one trial both go back to how things were before the first.
        control.run(command("output eDP-1 scale 150"), start);
        control.run(command("output eDP-1 scale 175"), start);
        control.run(command("revert"), start);
        assert_eq!(control.prefs.screen("eDP-1").scale, 100);
    }

    #[test]
    fn night_light_hours() {
        let mut prefs = Prefs { night: Night::Scheduled, ..Prefs::default() };
        assert!(prefs.night_active(23 * 60));
        assert!(prefs.night_active(3 * 60));
        assert!(!prefs.night_active(7 * 60));
        assert!(!prefs.night_active(12 * 60));
        (prefs.from, prefs.to) = (9 * 60, 17 * 60);
        assert!(prefs.night_active(12 * 60));
        assert!(!prefs.night_active(23 * 60));
        prefs.night = Night::Off;
        assert!(!prefs.night_active(12 * 60));
        assert_eq!(warm_factors(0), [1.0, 1.0, 1.0]);
        let [red, green, blue] = warm_factors(100);
        assert!(red == 1.0 && green < 0.8 && blue < 0.5 && blue < green);
        let ramps = warm_ramps(0, 256);
        assert_eq!((ramps[2][0], ramps[2][255]), (0, 65535));
    }

    #[test]
    fn modes_and_arrangement() {
        let mode = |width, height, refresh| ModeId { width, height, refresh };
        let laptop = vec![mode(2560, 1600, 165000), mode(1920, 1080, 60000), mode(1920, 1080, 59940)];
        let tv = vec![mode(3840, 2160, 60000), mode(1920, 1080, 60000)];
        assert_eq!(pick_mode(&laptop, None, 0), 0);
        assert_eq!(pick_mode(&laptop, Some(mode(1920, 1080, 59900)), 0), 2);
        assert_eq!(pick_mode(&laptop, Some(mode(800, 600, 60000)), 0), 0);
        assert_eq!(common_size(&[(&laptop, 0), (&tv, 0)]), Some((1920, 1080)));
        // A 1080p monitor that also lists 4K must not be mirrored at 4K.
        let small = vec![mode(1920, 1080, 60000), mode(3840, 2160, 30000)];
        assert_eq!(common_size(&[(&tv, 0), (&small, 0)]), Some((1920, 1080)));

        let screens = [((1920, 1080), Place::Right), ((1280, 1024), Place::Left), ((800, 600), Place::Right)];
        assert_eq!(arrange(&screens), [(1280, 0), (0, 0), (3200, 0)]);
        let stacked = [((1920, 1080), Place::Right), ((1920, 1080), Place::Above)];
        assert_eq!(arrange(&stacked), [(0, 1080), (0, 0)]);

        let custom = [
            ((2560, 1440), Place::Right, Some((0, 0))),
            ((1920, 1080), Place::Left, Some((-1920, 360))),
        ];
        assert_eq!(arrange_with_pos(&custom), [(1920, 0), (0, 360)]);
        assert_eq!(Command::parse("output HDMI-A-1 pos 1920,360"), Some(Command::Screen("HDMI-A-1".into(), Change::Pos(1920, 360))));
    }

    #[test]
    fn windows_are_kept_on_a_shrunken_screen() {
        let rect = |x, y, w, h| Rectangle::<i32, Logical>::new((x, y).into(), (w, h).into());
        let space = rect(0, 0, 1024, 560);
        assert_eq!(fit(rect(181, 47, 920, 640), space), rect(104, 0, 920, 560));
        assert_eq!(fit(rect(10, 20, 300, 200), space), rect(10, 20, 300, 200));
        assert_eq!(fit(rect(-50, 500, 300, 200), space), rect(0, 360, 300, 200));
    }
}
