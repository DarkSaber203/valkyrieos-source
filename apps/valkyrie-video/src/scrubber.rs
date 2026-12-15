//! Chapter-aware interactive timeline scrubber widget for `valkyrie-video`.
//!
//! Uses `iced::advanced::Widget` + `renderer.fill_quad` directly so rounded tracks,
//! chapter ticks, and thumbs render identically on both `wgpu` and `tiny-skia`.

use iced::{
    advanced::{
        layout::{self, Layout},
        renderer,
        widget::{tree, Tree},
        Clipboard, Shell, Widget,
    },
    border::Radius,
    event, mouse, Border, Color, Element, Length, Point, Rectangle, Renderer, Shadow, Size, Theme,
};
use valkyrie_theme::{with_alpha, Look};

use crate::mpv::Chapter;

#[derive(Default)]
struct ScrubberState {
    dragging: bool,
    hover_fraction: Option<f32>,
}

struct ScrubberWidget<'a, M> {
    progress: f32,
    duration: f64,
    chapters: &'a [Chapter],
    look: Look,
    on_seek: Box<dyn Fn(f32) -> M + 'a>,
}

impl<'a, M> Widget<M, Theme, Renderer> for ScrubberWidget<'a, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ScrubberState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ScrubberState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(24.0))
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fixed(24.0))
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: event::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let state = tree.state.downcast_mut::<ScrubberState>();
        let bounds = layout.bounds();
        let fraction_at = |pos: Point| -> f32 {
            if bounds.width <= 1.0 {
                0.0
            } else {
                ((pos.x - bounds.x) / bounds.width).clamp(0.0, 1.0)
            }
        };
        match event {
            event::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    state.dragging = true;
                    let frac = (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0);
                    state.hover_fraction = Some(frac);
                    shell.publish((self.on_seek)(frac));
                    return event::Status::Captured;
                }
            }
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.dragging {
                    state.dragging = false;
                    return event::Status::Captured;
                }
            }
            event::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(pos) = cursor.position() {
                    if state.dragging {
                        let frac = fraction_at(pos);
                        state.hover_fraction = Some(frac);
                        shell.publish((self.on_seek)(frac));
                        return event::Status::Captured;
                    } else if cursor.is_over(bounds) {
                        state.hover_fraction = Some(fraction_at(pos));
                    } else {
                        state.hover_fraction = None;
                    }
                }
            }
            event::Event::Mouse(mouse::Event::CursorLeft) => {
                if !state.dragging {
                    state.hover_fraction = None;
                }
            }
            _ => {}
        }
        event::Status::Ignored
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<ScrubberState>();
        if state.dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;

        let state = tree.state.downcast_ref::<ScrubberState>();
        let bounds = layout.bounds();
        let w = bounds.width;
        let h = bounds.height;
        if w <= 2.0 || h <= 2.0 {
            return;
        }
        let bar_h = if state.hover_fraction.is_some() || state.dragging { 7.0 } else { 5.0 };
        let bar_y = bounds.y + (h - bar_h) * 0.5;
        let rad = Radius::from(bar_h * 0.5);
        let progress = self.progress.clamp(0.0, 1.0);

        // Track rail background
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle::new(Point::new(bounds.x, bar_y), Size::new(w, bar_h)),
                border: Border { radius: rad, ..Default::default() },
                shadow: Shadow::default(),
            },
            with_alpha(self.look.text, 0.22),
        );

        // Hover preview fill
        if let Some(hf) = state.hover_fraction {
            let hw = (hf * w).clamp(0.0, w);
            if hw > 1.0 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle::new(Point::new(bounds.x, bar_y), Size::new(hw, bar_h)),
                        border: Border { radius: rad, ..Default::default() },
                        shadow: Shadow::default(),
                    },
                    with_alpha(self.look.text, 0.20),
                );
            }
        }

        // Played progress fill
        let pw = (progress * w).clamp(0.0, w);
        if pw > 1.0 {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(Point::new(bounds.x, bar_y), Size::new(pw, bar_h)),
                    border: Border { radius: rad, ..Default::default() },
                    shadow: Shadow::default(),
                },
                self.look.accent,
            );
        }

        // Chapter tick marks
        if self.duration > 0.0 {
            for ch in self.chapters {
                if ch.time <= 0.1 || ch.time >= self.duration {
                    continue;
                }
                let cx = bounds.x + ((ch.time / self.duration) as f32 * w).clamp(2.0, w - 2.0);
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle::new(
                            Point::new(cx - 1.0, bar_y - 2.0),
                            Size::new(2.0, bar_h + 4.0),
                        ),
                        border: Border { radius: Radius::from(1.0), ..Default::default() },
                        shadow: Shadow::default(),
                    },
                    Color::from_rgba(1.0, 1.0, 1.0, 0.85),
                );
            }
        }

        // Circular playhead thumb
        let knob_r = if state.dragging || state.hover_fraction.is_some() { 7.5 } else { 5.5 };
        let kx = bounds.x + pw.clamp(knob_r, (w - knob_r).max(knob_r));
        let ky = bounds.y + h * 0.5;
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle::new(
                    Point::new(kx - knob_r, ky - knob_r),
                    Size::new(knob_r * 2.0, knob_r * 2.0),
                ),
                border: Border {
                    color: self.look.accent,
                    width: 2.0,
                    radius: Radius::from(knob_r),
                },
                shadow: Shadow::default(),
            },
            Color::WHITE,
        );
    }
}

impl<'a, M: 'a> From<ScrubberWidget<'a, M>> for Element<'a, M> {
    fn from(w: ScrubberWidget<'a, M>) -> Self {
        Element::new(w)
    }
}

pub fn scrubber_view<'a, M: 'a>(
    progress: f32,
    duration: f64,
    chapters: &'a [Chapter],
    look: Look,
    on_seek: impl Fn(f32) -> M + 'a,
) -> Element<'a, M> {
    ScrubberWidget {
        progress,
        duration,
        chapters,
        look,
        on_seek: Box::new(on_seek),
    }
    .into()
}

/// Find the active chapter title at `position` seconds.
pub fn current_chapter(chapters: &[Chapter], position: f64) -> Option<&Chapter> {
    chapters.iter().rev().find(|c| position >= c.time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_active_chapter_at_playback_position() {
        let ch = vec![
            Chapter { title: "Intro".into(), time: 0.0 },
            Chapter { title: "Act I".into(), time: 120.0 },
            Chapter { title: "Finale".into(), time: 600.0 },
        ];
        assert_eq!(current_chapter(&ch, 30.0).unwrap().title, "Intro");
        assert_eq!(current_chapter(&ch, 250.0).unwrap().title, "Act I");
        assert_eq!(current_chapter(&ch, 900.0).unwrap().title, "Finale");
    }
}
