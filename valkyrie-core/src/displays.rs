//! What Odin says about the screens (`$XDG_RUNTIME_DIR/odin-displays`).

use std::fs;

/// A resolution and refresh rate (in thousandths of a hertz).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
}

impl Mode {
    fn parse(text: &str) -> Option<Mode> {
        let (size, refresh) = text.split_once('@')?;
        let (width, height) = size.split_once('x')?;
        Some(Mode { width: width.parse().ok()?, height: height.parse().ok()?, refresh: refresh.parse().ok()? })
    }

    /// As Odin's commands write it.
    pub fn code(self) -> String {
        format!("{}x{}@{}", self.width, self.height, self.refresh)
    }

    pub fn size(self) -> String {
        format!("{} × {}", self.width, self.height)
    }

    pub fn rate(self) -> String {
        let hertz = f64::from(self.refresh) / 1000.0;
        if (hertz - hertz.round()).abs() < 0.005 {
            format!("{} Hz", hertz.round())
        } else {
            format!("{hertz:.2} Hz")
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    /// The connector, such as "eDP-1".
    pub name: String,
    pub on: bool,
    pub mode: Mode,
    pub scale: u32,
    pub rotate: u32,
    pub place: String,
    pub position: (i32, i32),
    /// None when the screen cannot do adaptive sync.
    pub vrr: Option<bool>,
    /// None when the screen or its connection cannot do HDR.
    pub hdr: Option<bool>,
    /// Brightness of ordinary white in HDR, in nits.
    pub white: u32,
    /// Brightest the screen says it reaches, in nits; 0 if it does not say.
    pub peak: u32,
    pub millimetres: (u32, u32),
    /// Every mode, and whether the screen prefers it.
    pub modes: Vec<(Mode, bool)>,
}

impl Screen {
    pub fn title(&self) -> String {
        let kind = match self.name.split('-').next().unwrap_or("") {
            "eDP" | "LVDS" | "DSI" => "Built-in screen",
            "HDMI" => "HDMI",
            "DP" => "DisplayPort",
            "VGA" => "VGA",
            "DVI" => "DVI",
            _ => "Screen",
        };
        format!("{kind} ({})", self.name)
    }

    /// The diagonal in inches, if the screen reports its size.
    pub fn inches(&self) -> Option<f64> {
        let (width, height) = self.millimetres;
        (width > 0 && height > 0).then(|| f64::from(width).hypot(f64::from(height)) / 25.4)
    }

    /// Resolutions, largest first, each with whether the screen prefers it.
    pub fn sizes(&self) -> Vec<(Mode, bool)> {
        let mut sizes: Vec<(Mode, bool)> = Vec::new();
        for (mode, preferred) in &self.modes {
            match sizes.iter_mut().find(|(m, _)| (m.width, m.height) == (mode.width, mode.height)) {
                Some(found) => found.1 |= preferred,
                None => sizes.push((*mode, *preferred)),
            }
        }
        sizes.sort_by_key(|(m, _)| std::cmp::Reverse((m.width * m.height, m.width)));
        sizes
    }

    /// Refresh rates at the current resolution, fastest first.
    pub fn rates(&self) -> Vec<Mode> {
        let mut rates: Vec<Mode> = self
            .modes
            .iter()
            .map(|(m, _)| *m)
            .filter(|m| (m.width, m.height) == (self.mode.width, self.mode.height))
            .collect();
        rates.sort_by_key(|m| std::cmp::Reverse(m.refresh));
        rates.dedup();
        rates
    }

    /// Scales that still leave a usable desktop.
    pub fn scales(&self) -> Vec<u32> {
        let narrow = self.mode.width.min(self.mode.height);
        [100, 125, 150, 175, 200, 250, 300]
            .into_iter()
            .filter(|scale| *scale == 100 || *scale == self.scale || narrow * 100 / scale >= 520)
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Displays {
    pub primary: String,
    pub mirrored: bool,
    pub can_mirror: bool,
    /// "off", "on" or "scheduled".
    pub night: String,
    pub warmth: u32,
    pub from: String,
    pub to: String,
    pub night_active: bool,
    /// The hardware warms the colours itself; otherwise Odin lays a tint over the picture.
    pub night_ramp: bool,
    pub blank: u32,
    /// Seconds left to keep a change.
    pub trial: Option<u32>,
    pub screens: Vec<Screen>,
    /// Connected ports on a graphics card Odin does not use.
    pub unused: Vec<String>,
}

pub fn parse(text: &str) -> Displays {
    let mut displays = Displays::default();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let number = |s: &str| s.parse().unwrap_or(0);
        match fields.as_slice() {
            ["primary", name] => displays.primary = name.to_string(),
            ["mirror", on, can] => {
                displays.mirrored = *on == "on";
                displays.can_mirror = *can == "available";
            }
            ["night", night, warmth, from, to, active, how] => {
                displays.night = night.to_string();
                displays.warmth = number(warmth);
                displays.from = from.to_string();
                displays.to = to.to_string();
                displays.night_active = *active == "active";
                displays.night_ramp = *how == "ramp";
            }
            ["blank", seconds] => displays.blank = number(seconds),
            ["trial", seconds] => displays.trial = seconds.parse().ok(),
            ["unused", port] => displays.unused.push(port.to_string()),
            ["output", name, on, mode, scale, rotate, place, position, vrr, millimetres] => {
                let (x, y) = position.split_once(',').unwrap_or(("0", "0"));
                let (w, h) = millimetres.split_once('x').unwrap_or(("0", "0"));
                displays.screens.push(Screen {
                    name: name.to_string(),
                    on: *on == "on",
                    mode: Mode::parse(mode).unwrap_or_default(),
                    scale: number(scale),
                    rotate: number(rotate),
                    place: place.to_string(),
                    position: (x.parse().unwrap_or(0), y.parse().unwrap_or(0)),
                    vrr: match *vrr {
                        "on" => Some(true),
                        "off" => Some(false),
                        _ => None,
                    },
                    millimetres: (number(w), number(h)),
                    modes: Vec::new(),
                    ..Screen::default()
                });
            }
            ["hdr", name, state, white, peak] => {
                if let Some(screen) = displays.screens.iter_mut().find(|s| s.name == *name) {
                    screen.hdr = match *state {
                        "on" => Some(true),
                        "off" => Some(false),
                        _ => None,
                    };
                    screen.white = number(white);
                    screen.peak = number(peak);
                }
            }
            ["mode", name, mode, preferred] => {
                let screen = displays.screens.iter_mut().find(|s| s.name == *name);
                if let (Some(screen), Some(mode)) = (screen, Mode::parse(mode)) {
                    screen.modes.push((mode, *preferred == "preferred"));
                }
            }
            _ => {}
        }
    }
    displays
}

pub fn read() -> Displays {
    parse(&fs::read_to_string(crate::dirs::runtime().join("odin-displays")).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_odin_writes() {
        let text = "primary\teDP-1\nmirror\toff\tavailable\n\
            night\tscheduled\t60\t20:00\t07:00\tactive\tramp\nblank\t600\ntrial\t12\nunused\tDP-3\n\
            output\teDP-1\ton\t2560x1600@165004\t125\t0\tright\t0,0\toff\t344x215\n\
            hdr\teDP-1\ton\t203\t600\n\
            mode\teDP-1\t2560x1600@165004\tpreferred\nmode\teDP-1\t2560x1600@60002\t\n\
            mode\teDP-1\t1920x1200@60000\t\n\
            output\tHDMI-A-1\toff\t1920x1080@59940\t100\t90\tleft\t0,0\tunsupported\t0x0\n";
        let displays = parse(text);
        assert_eq!((displays.primary.as_str(), displays.trial, displays.blank), ("eDP-1", Some(12), 600));
        assert_eq!(displays.unused, ["DP-3"]);
        assert!(displays.can_mirror && !displays.mirrored && displays.night_active && displays.night_ramp);
        let laptop = &displays.screens[0];
        assert_eq!(laptop.title(), "Built-in screen (eDP-1)");
        assert_eq!(laptop.sizes().len(), 2);
        assert!(laptop.sizes()[0].1);
        assert_eq!(laptop.rates().iter().map(|m| m.rate()).collect::<Vec<_>>(), ["165 Hz", "60 Hz"]);
        assert_eq!(laptop.scales(), [100, 125, 150, 175, 200, 250, 300]);
        assert_eq!(laptop.inches().map(|i| i.round()), Some(16.0));
        assert_eq!((laptop.hdr, laptop.white, laptop.peak), (Some(true), 203, 600));
        let other = &displays.screens[1];
        assert_eq!(other.hdr, None);
        assert!(!other.on && other.vrr.is_none() && other.inches().is_none());
        assert_eq!(other.mode.rate(), "59.94 Hz");
        assert_eq!(parse("junk\noutput\tx\n"), Displays::default());
    }
}
