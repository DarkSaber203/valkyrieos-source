//! The animated sky behind the forecast, drawn on the GPU (or by tiny-skia when there is none):
//! a gradient for the time of day, drifting clouds, rain, snow, fog, lightning, and stars with
//! an aurora on clear nights. Every particle's place is worked out from its number and the time,
//! so nothing is stored and nothing grows. Counts are kept modest for software drawing.

use std::f32::consts::TAU;

use iced::{
    mouse,
    widget::canvas::{self, gradient, Frame, Path, Stroke},
    Color, Point, Rectangle, Renderer, Size, Theme,
};

use crate::forecast::Sky;

pub struct SkyView {
    pub sky: Sky,
    pub day: bool,
    /// An animation clock advanced only while animations are enabled.
    pub time: f32,
}

/// A repeatable "random" number in 0..1 for particle `i` and stream `salt`.
fn noise(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0x00FF_FFFF) as f32 / 0x0100_0000 as f32
}

/// The window's shape, so the sky keeps its rounded corners.
fn rounded(size: Size) -> Path {
    Path::rounded_rectangle(Point::ORIGIN, size, 16.0.into())
}

fn rgb(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::from_rgba8(r, g, b, a)
}

impl SkyView {
    fn colours(&self) -> (Color, Color) {
        match (self.sky, self.day) {
            (Sky::Clear | Sky::PartlyCloudy, true) => (rgb(46, 110, 178, 1.0), rgb(128, 182, 226, 1.0)),
            (Sky::Clear | Sky::PartlyCloudy, false) => (rgb(8, 14, 34, 1.0), rgb(24, 40, 72, 1.0)),
            (Sky::Thunder, _) => (rgb(22, 24, 36, 1.0), rgb(52, 56, 74, 1.0)),
            (Sky::Snow, true) => (rgb(104, 120, 140, 1.0), rgb(176, 188, 202, 1.0)),
            (Sky::Fog, true) => (rgb(118, 128, 138, 1.0), rgb(170, 176, 182, 1.0)),
            (_, true) => (rgb(70, 82, 100, 1.0), rgb(128, 140, 156, 1.0)),
            (_, false) => (rgb(14, 18, 28, 1.0), rgb(36, 42, 58, 1.0)),
        }
    }

    fn sky_gradient(&self, frame: &mut Frame, size: Size) {
        let (top, bottom) = self.colours();
        let fill = gradient::Linear::new(Point::ORIGIN, Point::new(0.0, size.height)).add_stop(0.0, top).add_stop(1.0, bottom);
        frame.fill(&rounded(size), fill);
    }

    fn sun_or_moon(&self, frame: &mut Frame, size: Size) {
        // Top middle: the place and temperature are on the left, the details card on the right.
        let centre = Point::new(size.width * 0.52, size.height * 0.17);
        if self.day {
            let pulse = 1.0 + 0.04 * (self.time * 0.8).sin();
            for (radius, alpha) in [(120.0, 0.07), (80.0, 0.12), (52.0, 0.25)] {
                frame.fill(&Path::circle(centre, radius * pulse), rgb(255, 220, 140, alpha));
            }
            frame.fill(&Path::circle(centre, 34.0), rgb(255, 236, 180, 1.0));
        } else {
            frame.fill(&Path::circle(centre, 70.0), rgb(200, 210, 240, 0.05));
            frame.fill(&Path::circle(centre, 42.0), rgb(200, 210, 240, 0.08));
            frame.fill(&Path::circle(centre, 24.0), rgb(230, 235, 248, 0.96));
            for (dx, dy, r) in [(-7.0, -5.0, 5.0), (6.0, 7.0, 4.0), (8.0, -8.0, 2.6), (-3.0, 10.0, 2.2)] {
                frame.fill(&Path::circle(Point::new(centre.x + dx, centre.y + dy), r), rgb(196, 204, 224, 0.55));
            }
        }
    }

    fn stars(&self, frame: &mut Frame, size: Size) {
        for i in 0..90 {
            let x = noise(i, 1) * size.width;
            let y = noise(i, 2) * size.height * 0.7;
            let twinkle = 0.45 + 0.55 * (self.time * (0.6 + noise(i, 3) * 1.8) + noise(i, 4) * TAU).sin().abs();
            frame.fill(&Path::circle(Point::new(x, y), 0.6 + noise(i, 5) * 1.1), rgb(240, 244, 255, 0.8 * twinkle));
        }
    }

    /// Green-to-violet ribbons that wave slowly.
    fn aurora(&self, frame: &mut Frame, size: Size) {
        let bands = [(0.18, rgb(80, 250, 170, 0.0), rgb(80, 250, 170, 0.22)), (0.28, rgb(110, 140, 255, 0.0), rgb(150, 110, 255, 0.16))];
        for (n, (height, clear, colour)) in bands.into_iter().enumerate() {
            let phase = self.time * (0.16 + n as f32 * 0.05) + n as f32 * 1.7;
            let base = size.height * height;
            let steps = 48;
            let ribbon = Path::new(|p| {
                for s in 0..=steps {
                    let x = size.width * s as f32 / steps as f32;
                    let u = x / size.width;
                    let y = base + (u * 5.0 + phase).sin() * 26.0 + (u * 11.0 - phase * 1.3).sin() * 10.0;
                    if s == 0 { p.move_to(Point::new(x, y)) } else { p.line_to(Point::new(x, y)) }
                }
                for s in (0..=steps).rev() {
                    let x = size.width * s as f32 / steps as f32;
                    let u = x / size.width;
                    let y = base + 110.0 + (u * 4.0 + phase * 0.8).sin() * 30.0;
                    p.line_to(Point::new(x, y));
                }
                p.close();
            });
            let fill = gradient::Linear::new(Point::new(0.0, base - 30.0), Point::new(0.0, base + 140.0))
                .add_stop(0.0, colour)
                .add_stop(1.0, clear);
            frame.fill(&ribbon, fill);
        }
    }

    /// Soft clouds of overlapping circles, drifting right and wrapping around.
    fn clouds(&self, frame: &mut Frame, size: Size, count: u32, alpha: f32, dark: bool) {
        let shade = if dark { rgb(70, 76, 92, alpha) } else if self.day { rgb(250, 252, 255, alpha) } else { rgb(120, 130, 150, alpha) };
        let span = size.width + 400.0;
        for i in 0..count {
            let speed = 6.0 + noise(i, 10) * 10.0;
            let x = (noise(i, 11) * span + self.time * speed) % span - 200.0;
            let y = 30.0 + noise(i, 12) * size.height * 0.4;
            let scale = 0.7 + noise(i, 13) * 0.9;
            for (dx, dy, r) in [(-46.0, 8.0, 30.0), (-14.0, -10.0, 42.0), (26.0, -2.0, 36.0), (56.0, 10.0, 26.0), (0.0, 14.0, 34.0)] {
                frame.fill(&Path::circle(Point::new(x + dx * scale, y + dy * scale), r * scale), shade);
            }
        }
    }

    fn rain(&self, frame: &mut Frame, size: Size, count: u32, heavy: bool) {
        let colour = rgb(190, 210, 235, if heavy { 0.55 } else { 0.4 });
        let stroke = Stroke::default().with_color(colour).with_width(if heavy { 1.4 } else { 1.0 });
        let length = if heavy { 18.0 } else { 11.0 };
        for i in 0..count {
            let speed = 520.0 + noise(i, 20) * 260.0;
            let x = noise(i, 21) * (size.width + 60.0);
            let y = (noise(i, 22) * size.height + self.time * speed) % (size.height + 40.0) - 20.0;
            let slant = 0.18;
            frame.stroke(&Path::line(Point::new(x, y), Point::new(x - length * slant, y + length)), stroke.clone());
        }
    }

    fn snow(&self, frame: &mut Frame, size: Size) {
        for i in 0..110 {
            let speed = 28.0 + noise(i, 30) * 40.0;
            let drift = (self.time * (0.5 + noise(i, 31)) + noise(i, 32) * TAU).sin() * 18.0;
            let x = noise(i, 33) * size.width + drift;
            let y = (noise(i, 34) * size.height + self.time * speed) % (size.height + 20.0) - 10.0;
            let radius = 1.2 + noise(i, 35) * 2.4;
            frame.fill(&Path::circle(Point::new(x, y), radius), rgb(250, 252, 255, 0.85));
        }
    }

    fn fog(&self, frame: &mut Frame, size: Size) {
        for band in 0..5 {
            let y = size.height * (0.35 + band as f32 * 0.13);
            let shift = (self.time * (0.12 + band as f32 * 0.03) + band as f32).sin() * 60.0;
            let mist = Path::new(|p| {
                p.move_to(Point::new(-80.0 + shift, y));
                p.bezier_curve_to(
                    Point::new(size.width * 0.3 + shift, y - 40.0),
                    Point::new(size.width * 0.7 + shift, y + 40.0),
                    Point::new(size.width + 80.0 + shift, y),
                );
                p.line_to(Point::new(size.width + 80.0 + shift, y + 70.0));
                p.line_to(Point::new(-80.0 + shift, y + 70.0));
                p.close();
            });
            frame.fill(&mist, rgb(220, 224, 230, 0.12));
        }
    }

    /// A flash and a bolt for a moment every few seconds.
    fn lightning(&self, frame: &mut Frame, size: Size) {
        let period = 5.5;
        let strike = (self.time / period).floor() as u32;
        let since = self.time % period;
        if since > 0.35 {
            return;
        }
        let flash = (1.0 - since / 0.35).powi(2);
        frame.fill_rectangle(Point::ORIGIN, size, rgb(220, 226, 255, 0.28 * flash));
        let mut x = size.width * (0.2 + noise(strike, 40) * 0.6);
        let mut y = 0.0;
        let bolt = Path::new(|p| {
            p.move_to(Point::new(x, y));
            for step in 0..9 {
                x += (noise(strike * 16 + step, 41) - 0.5) * 60.0;
                y += size.height * 0.07;
                p.line_to(Point::new(x, y));
            }
        });
        frame.stroke(&bolt, Stroke::default().with_color(rgb(240, 244, 255, 0.9 * flash)).with_width(2.4));
    }
}

impl<Message> canvas::Program<Message> for SkyView {
    type State = ();

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        self.sky_gradient(&mut frame, size);
        match self.sky {
            Sky::Clear => {
                if !self.day {
                    self.stars(&mut frame, size);
                    self.aurora(&mut frame, size);
                }
                self.sun_or_moon(&mut frame, size);
            }
            Sky::PartlyCloudy => {
                if !self.day {
                    self.stars(&mut frame, size);
                }
                self.sun_or_moon(&mut frame, size);
                self.clouds(&mut frame, size, 4, 0.75, false);
            }
            Sky::Cloudy => self.clouds(&mut frame, size, 8, 0.5, !self.day),
            Sky::Fog => {
                self.clouds(&mut frame, size, 5, 0.3, false);
                self.fog(&mut frame, size);
            }
            Sky::Drizzle => {
                self.clouds(&mut frame, size, 6, 0.45, true);
                self.rain(&mut frame, size, 70, false);
            }
            Sky::Rain => {
                self.clouds(&mut frame, size, 7, 0.5, true);
                self.rain(&mut frame, size, 150, true);
            }
            Sky::Snow => {
                self.clouds(&mut frame, size, 6, 0.4, false);
                self.snow(&mut frame, size);
            }
            Sky::Thunder => {
                self.clouds(&mut frame, size, 8, 0.55, true);
                self.rain(&mut frame, size, 150, true);
                self.lightning(&mut frame, size);
            }
        }
        // Darken the bottom a little so the forecast cards read well on any sky.
        let shade = gradient::Linear::new(Point::new(0.0, size.height * 0.45), Point::new(0.0, size.height))
            .add_stop(0.0, Color::from_rgba(0.0, 0.0, 0.0, 0.0))
            .add_stop(1.0, Color::from_rgba(0.0, 0.0, 0.0, 0.35));
        frame.fill(&rounded(size), shade);
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::noise;

    #[test]
    fn particles_are_spread_and_repeatable() {
        let values: Vec<f32> = (0..1000).map(|i| noise(i, 7)).collect();
        assert!(values.iter().all(|v| (0.0..1.0).contains(v)));
        assert_eq!(noise(42, 7), noise(42, 7));
        let low = values.iter().filter(|v| **v < 0.5).count();
        assert!((400..600).contains(&low), "{low}");
    }
}
