//! The volume, brightness and workspace pop-up's logic. Odin runs `valkyrie-osd volume
//! up|down|mute`, `valkyrie-osd brightness up|down` for the keys on the keyboard, and
//! `valkyrie-osd workspace N` when the workspace changes. The first one shows the pop-up; later
//! ones send their result to it through a socket.

use std::path::PathBuf;

use crate::run;

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
/// As many as Odin has.
pub const WORKSPACES: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub brightness: bool,
    pub percent: u32,
    pub muted: bool,
    /// The workspace just switched to (from 1), shown as a position along the bar; 0 if this is
    /// about volume or brightness.
    pub workspace: u32,
}

impl Level {
    pub fn encode(self) -> String {
        format!("{} {} {} {}", u8::from(self.brightness), self.percent, u8::from(self.muted), self.workspace)
    }

    pub fn decode(text: &str) -> Option<Level> {
        let mut parts = text.split_whitespace();
        Some(Level {
            brightness: parts.next()? == "1",
            percent: parts.next()?.parse().ok()?,
            muted: parts.next()? == "1",
            workspace: parts.next().and_then(|w| w.parse().ok()).unwrap_or(0),
        })
    }

    pub fn icon(self) -> &'static str {
        match self.percent {
            _ if self.workspace > 0 => "view-grid-symbolic",
            _ if self.brightness => "display-brightness-symbolic",
            _ if self.muted => "audio-volume-muted-symbolic",
            0..=33 => "audio-volume-low-symbolic",
            34..=66 => "audio-volume-medium-symbolic",
            _ => "audio-volume-high-symbolic",
        }
    }

    /// "40%", or "2/4" for a workspace.
    pub fn text(self) -> String {
        if self.workspace > 0 {
            format!("{}/{WORKSPACES}", self.workspace)
        } else {
            format!("{}%", self.percent)
        }
    }
}

/// `brightnessctl -m` prints "device,class,current,percent%,max".
pub fn parse_brightness(text: &str) -> Option<u32> {
    text.lines().next()?.split(',').nth(3)?.trim().trim_end_matches('%').parse().ok()
}

/// Make the change and report where things stand. None if this computer cannot do it.
pub fn change(what: &str, how: &str) -> Option<Level> {
    match what {
        "volume" => {
            match how {
                "up" => run::output("wpctl", &["set-volume", "-l", "1.0", SINK, "5%+"]),
                "down" => run::output("wpctl", &["set-volume", SINK, "5%-"]),
                "mute" => run::output("wpctl", &["set-mute", SINK, "toggle"]),
                _ => return None,
            };
            let (percent, muted) = run::volume()?;
            Some(Level { brightness: false, percent, muted, workspace: 0 })
        }
        "brightness" => {
            let step = match how {
                "up" => "5%+",
                "down" => "5%-",
                _ => return None,
            };
            // -n: never go fully dark.
            let report = run::output("brightnessctl", &["-m", "--class=backlight", "-n2", "set", step])?;
            Some(Level { brightness: true, percent: parse_brightness(&report)?, muted: false, workspace: 0 })
        }
        "workspace" => {
            let number: u32 = how.parse().ok().filter(|n| (1..=WORKSPACES).contains(n))?;
            Some(Level { brightness: false, percent: number * 100 / WORKSPACES, muted: false, workspace: number })
        }
        _ => None,
    }
}

pub fn socket() -> PathBuf {
    crate::dirs::runtime().join("valkyrie-osd.sock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_and_brightness_text() {
        let level = Level { brightness: true, percent: 40, muted: false, workspace: 0 };
        assert_eq!(Level::decode(&level.encode()), Some(level));
        assert_eq!(level.text(), "40%");
        assert_eq!(Level::decode("junk"), None);
        let moved = Level { brightness: false, percent: 50, muted: false, workspace: 2 };
        assert_eq!(Level::decode(&moved.encode()), Some(moved));
        assert_eq!(moved.text(), "2/4");
        assert_eq!(Level::decode("0 30 0").map(|l| l.workspace), Some(0));
        assert_eq!(parse_brightness("intel_backlight,backlight,9600,50%,19200\n"), Some(50));
        assert_eq!(parse_brightness(""), None);
        assert_eq!(parse_brightness("a,b,c"), None);
    }
}
