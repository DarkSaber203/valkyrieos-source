//! Shared ValkyrieOS frosted-glass theme, colors, CSD window chrome, MPRIS2 server, and
//! XDG FileChooser portal helper for `iced` Wayland applications.

pub mod icons;
pub mod mpris;
pub mod portal;
#[cfg(feature = "mpv")]
pub mod mpv;

pub use icons::{icon, Icon};

use iced::{
    border::Radius,
    widget::{button, container, mouse_area, row, scrollable, slider, text, text_editor, text_input, Space},
    Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Vector,
};
use valkyrie_core::{
    config::Settings,
    theme::{self, CONTRAST_ACCENT},
};

/// Live ValkyrieOS visual palette read from `~/.config/valkyrie/settings.conf`.
#[derive(Clone, Debug)]
pub struct Look {
    pub theme_id: String,
    pub bg: Color,
    pub panel: Color,
    pub raised: Color,
    pub border: Color,
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent_ink: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
    pub window_opacity: f32,
    pub contrast: bool,
    pub light: bool,
    pub text_scale: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self::from_settings(&Settings::default())
    }
}

pub fn hex_color(hex: &str, alpha: f32) -> Color {
    let [r, g, b] = theme::rgb(hex);
    Color::from_rgba(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        alpha.clamp(0.0, 1.0),
    )
}

pub fn with_alpha(c: Color, alpha: f32) -> Color {
    Color { a: alpha.clamp(0.0, 1.0), ..c }
}

impl Look {
    pub fn load() -> Self {
        Self::from_settings(&Settings::load())
    }

    pub fn from_settings(settings: &Settings) -> Self {
        let t = theme::theme(&settings.theme);
        let contrast = t.id == "contrast";
        let light = t.id == "light";
        let accent_hex = if contrast { CONTRAST_ACCENT } else { theme::accent(&settings.accent) };
        let window_opacity = if contrast {
            1.0
        } else {
            (settings.window_opacity.clamp(40, 100) as f32) / 100.0
        };
        let text_scale = (settings.text_size.clamp(75, 160) as f32) / 100.0;
        Self {
            theme_id: t.id.to_string(),
            bg: hex_color(t.bg, 1.0),
            panel: hex_color(t.panel, 1.0),
            raised: hex_color(t.raised, 1.0),
            border: hex_color(t.border, 1.0),
            text: hex_color(t.text, 1.0),
            dim: hex_color(t.dim, 1.0),
            accent: hex_color(accent_hex, 1.0),
            accent_ink: if contrast { Color::BLACK } else { hex_color("#0D0F14", 1.0) },
            danger: hex_color("#BF616A", 1.0),
            success: hex_color("#A3BE8C", 1.0),
            warning: hex_color("#EBCB8B", 1.0),
            window_opacity,
            contrast,
            light,
            text_scale,
        }
    }

    pub fn sz(&self, px: f32) -> f32 {
        (px * self.text_scale).round()
    }

    pub fn iced_theme(&self) -> iced::Theme {
        iced::Theme::custom(
            "ValkyrieOS".to_string(),
            iced::theme::Palette {
                background: self.bg,
                text: self.text,
                primary: self.accent,
                success: self.success,
                danger: self.danger,
            },
        )
    }

    /// Subtle translucent glass rim used on outer windows and layered cards.
    pub fn glass_rim(&self, strength: f32) -> Color {
        if self.contrast {
            self.text
        } else if self.light {
            Color::from_rgba(0.18, 0.21, 0.28, strength)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, strength)
        }
    }

    /// Outer frameless translucent glass window shell.
    pub fn window_frame(&self, radius: f32) -> container::Style {
        container::Style {
            background: Some(Background::Color(with_alpha(self.bg, self.window_opacity))),
            border: Border {
                color: if self.contrast {
                    self.text
                } else {
                    with_alpha(self.accent, 0.30)
                },
                width: if self.contrast { 2.0 } else { 1.0 },
                radius: Radius::from(radius),
            },
            text_color: Some(self.text),
            shadow: Shadow::default(),
        }
    }

    /// Layered frosted-glass card (eXtern OS-inspired inner highlight + subtle depth).
    pub fn glass_card(&self, radius: f32, alpha: f32) -> container::Style {
        container::Style {
            background: Some(Background::Color(with_alpha(
                self.panel,
                if self.contrast { 1.0 } else { alpha },
            ))),
            border: Border {
                color: if self.contrast {
                    self.text
                } else {
                    self.glass_rim(0.12)
                },
                width: if self.contrast { 2.0 } else { 1.0 },
                radius: Radius::from(radius),
            },
            text_color: Some(self.text),
            shadow: if self.contrast {
                Shadow::default()
            } else {
                Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.28),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 18.0,
                }
            },
        }
    }

    /// Slim vertical icon rail surface.
    pub fn glass_rail(&self) -> container::Style {
        container::Style {
            background: Some(Background::Color(with_alpha(
                self.bg,
                if self.contrast { 1.0 } else { 0.58 },
            ))),
            border: Border {
                color: self.glass_rim(0.08),
                width: 1.0,
                radius: Radius::from(14.0),
            },
            text_color: Some(self.text),
            shadow: Shadow::default(),
        }
    }

    /// Floating OSD pill / bar over video or album art.
    pub fn glass_osd(&self, radius: f32) -> container::Style {
        container::Style {
            background: Some(Background::Color(with_alpha(
                self.bg,
                if self.contrast { 0.98 } else { 0.78 },
            ))),
            border: Border {
                color: if self.contrast {
                    self.text
                } else {
                    self.glass_rim(0.18)
                },
                width: if self.contrast { 2.0 } else { 1.0 },
                radius: Radius::from(radius),
            },
            text_color: Some(self.text),
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                offset: Vector::new(0.0, 8.0),
                blur_radius: 24.0,
            },
        }
    }

    /// Primary accent-filled pill button.
    pub fn primary_button(&self, status: button::Status) -> button::Style {
        let bg = match status {
            button::Status::Hovered => with_alpha(self.accent, 0.92),
            button::Status::Pressed => with_alpha(self.accent, 0.78),
            button::Status::Disabled => with_alpha(self.accent, 0.35),
            button::Status::Active => self.accent,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: self.accent_ink,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(10.0),
            },
            shadow: Shadow::default(),
        }
    }

    /// Translucent glass button (optional active highlight for selected tabs/toggles).
    pub fn glass_button(&self, active: bool, status: button::Status) -> button::Style {
        let bg = if active {
            match status {
                button::Status::Hovered => with_alpha(self.accent, 0.34),
                _ => with_alpha(self.accent, 0.24),
            }
        } else {
            match status {
                button::Status::Hovered => with_alpha(self.raised, 0.85),
                button::Status::Pressed => with_alpha(self.raised, 0.98),
                _ => with_alpha(self.raised, 0.42),
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { self.accent } else { self.text },
            border: Border {
                color: if active {
                    with_alpha(self.accent, 0.55)
                } else if self.contrast {
                    self.text
                } else {
                    self.glass_rim(0.10)
                },
                width: 1.0,
                radius: Radius::from(10.0),
            },
            shadow: Shadow::default(),
        }
    }

    /// Subtle icon/rail button (transparent until hovered or active).
    pub fn ghost_button(&self, active: bool, status: button::Status) -> button::Style {
        let bg = if active {
            with_alpha(self.accent, 0.24)
        } else {
            match status {
                button::Status::Hovered => with_alpha(self.raised, 0.72),
                button::Status::Pressed => with_alpha(self.accent, 0.20),
                _ => Color::TRANSPARENT,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { self.accent } else { self.text },
            border: Border {
                color: if active { with_alpha(self.accent, 0.55) } else { Color::TRANSPARENT },
                width: if active { 1.0 } else { 0.0 },
                radius: Radius::from(10.0),
            },
            shadow: Shadow::default(),
        }
    }

    /// Danger button (close / remove).
    pub fn danger_button(&self, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(if hovered {
                self.danger
            } else {
                Color::TRANSPARENT
            })),
            text_color: if hovered { hex_color("#ECEFF4", 1.0) } else { self.dim },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(8.0),
            },
            shadow: Shadow::default(),
        }
    }

    pub fn slider_style(&self, status: slider::Status) -> slider::Style {
        let active_handle = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
        slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(self.accent),
                    Background::Color(with_alpha(self.border, 0.8)),
                ),
                width: 4.0,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: Radius::from(2.0),
                },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle {
                    radius: if active_handle { 7.5 } else { 6.0 },
                },
                background: Background::Color(if active_handle { self.text } else { self.accent }),
                border_width: 1.5,
                border_color: self.bg,
            },
        }
    }

    pub fn input_style(&self, status: text_input::Status) -> text_input::Style {
        let focused = matches!(status, text_input::Status::Focused);
        text_input::Style {
            background: Background::Color(with_alpha(self.raised, 0.72)),
            border: Border {
                color: if focused { self.accent } else { self.glass_rim(0.14) },
                width: if focused { 1.5 } else { 1.0 },
                radius: Radius::from(10.0),
            },
            icon: self.dim,
            placeholder: self.dim,
            value: self.text,
            selection: with_alpha(self.accent, 0.35),
        }
    }

    pub fn editor_style(&self, status: text_editor::Status) -> text_editor::Style {
        let focused = matches!(status, text_editor::Status::Focused);
        text_editor::Style {
            background: Background::Color(with_alpha(self.panel, 0.45)),
            border: Border {
                color: if focused { with_alpha(self.accent, 0.45) } else { self.glass_rim(0.10) },
                width: 1.0,
                radius: Radius::from(12.0),
            },
            icon: self.dim,
            placeholder: with_alpha(self.dim, 0.7),
            value: self.text,
            selection: with_alpha(self.accent, 0.35),
        }
    }

    pub fn scrollable_style(&self, status: scrollable::Status) -> scrollable::Style {
        let hovered = matches!(
            status,
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. }
        );
        let scroller = scrollable::Scroller {
            color: with_alpha(self.dim, if hovered { 0.65 } else { 0.28 }),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(4.0),
            },
        };
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller,
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
        }
    }
}

/// Shared frameless CSD title bar for ValkyrieOS `iced` windows.
pub fn title_bar<'a, M: Clone + 'a>(
    look: &'a Look,
    badge: Icon,
    title: &'a str,
    subtitle: Option<&str>,
    on_drag: M,
    on_minimize: M,
    on_maximize: M,
    on_close: M,
) -> Element<'a, M> {
    let look_pill = look.clone();
    let look_btn1 = look.clone();
    let look_btn2 = look.clone();
    let look_close = look.clone();

    let title_chip = container(
        row![
            icon(badge, 14.0, look.accent),
            text(title)
                .size(look.sz(12.5))
                .color(look.text),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([5, 12]))
    .style(move |_| container::Style {
        background: Some(Background::Color(with_alpha(look_pill.raised, 0.72))),
        border: Border {
            color: look_pill.glass_rim(0.12),
            width: 1.0,
            radius: Radius::from(10.0),
        },
        ..Default::default()
    });

    let mut left_row = row![title_chip].spacing(10).align_y(Alignment::Center);
    if let Some(sub) = subtitle.filter(|s| !s.is_empty()) {
        left_row = left_row.push(text(sub.to_string()).size(look.sz(11.5)).color(look.dim));
    }

    let drag_region = mouse_area(
        row![left_row, Space::with_width(Length::Fill)]
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .on_press(on_drag);

    let min_btn = button(icon(Icon::Minimize, 13.0, look.dim))
        .padding(Padding::from([6, 9]))
        .style(move |_, s| look_btn1.ghost_button(false, s))
        .on_press(on_minimize);

    let max_btn = button(icon(Icon::Maximize, 12.0, look.dim))
        .padding(Padding::from([6, 9]))
        .style(move |_, s| look_btn2.ghost_button(false, s))
        .on_press(on_maximize);

    let close_btn = button(icon(Icon::Close, 13.0, look.text))
        .padding(Padding::from([6, 9]))
        .style(move |_, s| look_close.danger_button(s))
        .on_press(on_close);

    container(
        row![drag_region, min_btn, max_btn, close_btn]
            .spacing(4)
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .padding(Padding::from([8, 12]))
    .width(Length::Fill)
    .into()
}

/// Format seconds as `M:SS` or `H:MM:SS`.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0:00".to_string();
    }
    let total = seconds.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_short_and_long_durations() {
        assert_eq!(format_time(-5.0), "0:00");
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.9), "1:05");
        assert_eq!(format_time(3661.0), "1:01:01");
    }

    #[test]
    fn high_contrast_forces_solid_opacity_and_yellow_accent() {
        let mut s = Settings::default();
        s.theme = "contrast".into();
        s.window_opacity = 55;
        let look = Look::from_settings(&s);
        assert!(look.contrast);
        assert_eq!(look.window_opacity, 1.0);
        assert_eq!(look.accent, hex_color(CONTRAST_ACCENT, 1.0));
    }

    #[test]
    fn normal_theme_respects_window_opacity_clamping() {
        let mut s = Settings::default();
        s.window_opacity = 82;
        let look = Look::from_settings(&s);
        assert!((look.window_opacity - 0.82).abs() < 0.001);
        s.window_opacity = 10;
        let clamped = Look::from_settings(&s);
        assert!((clamped.window_opacity - 0.40).abs() < 0.001);
    }
}
