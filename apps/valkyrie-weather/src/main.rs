//! `valkyrie-weather` (Skaði): the ValkyrieOS weather app. The forecast comes from Open-Meteo
//! (free, no account); the sky behind it is drawn live to match the weather. The last forecast
//! is kept, so it still shows without a connection.

mod forecast;
mod sky;

use std::time::{Duration, Instant};

use iced::{
    event, mouse,
    widget::{
        button, canvas, column, container, mouse_area, row, scrollable, stack, svg, text, text_input, Column, Row,
        Space,
    },
    window, Alignment, Background, Border, Color, Element, Length, Padding, Point, Size, Subscription, Task,
};
use valkyrie_core::config::Settings;
use valkyrie_theme::{icon, title_bar, with_alpha, Icon, Look};

use crate::forecast::{Forecast, Place, Prefs, Saved};

const APP_ID: &str = "org.valkyrieos.Weather";
fn search_id() -> text_input::Id {
    text_input::Id::new("skadi-search")
}

#[derive(Debug, Clone)]
enum Message {
    Frame,
    ReloadLook,
    PointerMoved(Point),
    PointerReleased,
    WindowResized(Size),
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowStartResize,
    WindowClose,
    Refresh,
    Fetched(Place, bool, Result<Saved, String>),
    OpenSearch,
    CloseSearch,
    SearchChanged(String),
    Search,
    Found(u64, Result<Vec<Place>, String>),
    Pick(Place),
    SwitchPlace(Place),
    ForgetPlace(Place),
    ToggleUnits,
    ToggleAnimations,
    ToggleAlerts,
    CycleRefresh,
    CycleHours,
    UseLocation,
    Located(Result<Place, String>),
    ToggleSettings,
    Focus(bool),
}

struct Skadi {
    look: Look,
    clock_24h: bool,
    prefs: Prefs,
    saved: Option<Saved>,
    forecast: Option<Forecast>,
    /// Why the last fetch failed, while showing an older forecast (or none).
    problem: Option<String>,
    loading: bool,
    searching: bool,
    show_settings: bool,
    query: String,
    results: Vec<Place>,
    search_note: String,
    search_generation: u64,
    alert_keys: Vec<String>,
    location_note: Option<String>,
    started: Instant,
    last_frame: Instant,
    time: f32,
    /// The window has the keyboard focus. Behind other windows the sky moves at a few frames a
    /// second, to spare the processor.
    focused: bool,
    system_animations: bool,
    window_size: Size,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
}

impl Skadi {
    fn new() -> (Self, Task<Message>) {
        let prefs = forecast::load_prefs();
        let alert_keys = prefs.alerts_seen.clone();
        let saved = prefs.place.as_ref().and_then(|place| forecast::load_saved(place, prefs.fahrenheit));
        let forecast = saved.as_ref().and_then(|s| forecast::parse_saved(s, prefs.hours_to_show).ok());
        let mut app = Self {
            look: Look::load(),
            clock_24h: Settings::load().clock_24h,
            searching: prefs.place.is_none(),
            show_settings: false,
            prefs,
            saved,
            forecast,
            problem: None,
            loading: false,
            query: String::new(),
            results: Vec::new(),
            search_note: String::new(),
            search_generation: 0,
            alert_keys,
            location_note: None,
            started: Instant::now(),
            last_frame: Instant::now(),
            time: 3.0,
            focused: true,
            system_animations: valkyrie_core::session::Session::load().animations,
            window_size: Size::new(980.0, 700.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
        };
        let task = if app.searching { text_input::focus(search_id()) } else { app.refresh() };
        (app, task)
    }

    fn refresh(&mut self) -> Task<Message> {
        let Some(place) = self.prefs.place.clone() else { return Task::none() };
        if self.loading {
            return Task::none();
        }
        self.loading = true;
        let fahrenheit = self.prefs.fahrenheit;
        let requested_place = place.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || forecast::fetch(&place, fahrenheit))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |result| Message::Fetched(requested_place.clone(), fahrenheit, result),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Frame => {
                let now = Instant::now();
                let elapsed = now.saturating_duration_since(self.last_frame).as_secs_f32();
                self.last_frame = now;
                if self.animations_enabled() {
                    self.time += elapsed;
                }
                let refresh_after = Duration::from_secs(u64::from(self.prefs.refresh_minutes) * 60);
                let stale = self.prefs.refresh_minutes > 0 && self.saved.as_ref().is_none_or(|s| forecast::now_seconds().saturating_sub(s.fetched) > refresh_after.as_secs());
                if stale && !self.loading && self.problem.is_none() && self.prefs.place.is_some() {
                    return self.refresh();
                }
            }
            Message::ReloadLook => {
                self.look = Look::load();
                self.clock_24h = Settings::load().clock_24h;
                self.system_animations = valkyrie_core::session::Session::load().animations;
                // Try again now and then after a failure (the connection may be back).
                if self.problem.is_some() && !self.loading && self.started.elapsed().as_secs() % 60 < 2 {
                    return self.refresh();
                }
            }
            Message::PointerMoved(p) => {
                self.cursor_pos = p;
                if let Some((start, size)) = self.resizing {
                    let w = (size.width + p.x - start.x).max(640.0);
                    let h = (size.height + p.y - start.y).max(480.0);
                    return window::get_latest().and_then(move |id| window::resize(id, Size::new(w, h)));
                }
            }
            Message::PointerReleased => self.resizing = None,
            Message::WindowResized(size) => self.window_size = size,
            Message::WindowDrag => return window::get_latest().and_then(window::drag),
            Message::WindowMinimize => return window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => return window::get_latest().and_then(window::toggle_maximize),
            Message::WindowStartResize => self.resizing = Some((self.cursor_pos, self.window_size)),
            Message::WindowClose => return window::get_latest().and_then(window::close),
            Message::Refresh => {
                self.problem = None;
                return self.refresh();
            }
            Message::Fetched(requested_place, requested_fahrenheit, result) => {
                self.loading = false;
                if self.prefs.place.as_ref() != Some(&requested_place) || self.prefs.fahrenheit != requested_fahrenheit {
                    return self.refresh();
                }
                match result {
                    Ok(saved) => {
                        self.forecast = forecast::parse_saved(&saved, self.prefs.hours_to_show).ok();
                        if self.prefs.alerts_enabled {
                            let mut new_notice = false;
                            for (key, notice) in forecast::alerts(&saved) {
                                if !self.alert_keys.contains(&key) {
                                    valkyrie_core::run::notify("Skaði weather heads-up", &notice);
                                    self.alert_keys.push(key);
                                    new_notice = true;
                                }
                            }
                            // Keep the newest 32: dropping new keys instead would repeat their notices.
                            let extra = self.alert_keys.len().saturating_sub(32);
                            self.alert_keys.drain(..extra);
                            if new_notice {
                                self.prefs.alerts_seen = self.alert_keys.clone();
                                forecast::save_prefs(&self.prefs);
                            }
                        }
                        forecast::save_saved(&saved);
                        self.saved = Some(saved);
                        self.problem = None;
                    }
                    Err(e) => self.problem = Some(e),
                }
            }
            Message::OpenSearch => {
                self.searching = true;
                self.show_settings = false;
                return text_input::focus(search_id());
            }
            Message::CloseSearch => {
                self.search_generation = self.search_generation.wrapping_add(1);
                if self.prefs.place.is_some() {
                    self.searching = false;
                }
            }
            Message::SearchChanged(q) => {
                self.query = q;
                self.search_generation = self.search_generation.wrapping_add(1);
                self.results.clear();
                self.search_note.clear();
            }
            Message::Search => {
                let query = self.query.trim().to_string();
                if query.chars().count() < 2 {
                    return Task::none();
                }
                self.search_generation = self.search_generation.wrapping_add(1);
                let generation = self.search_generation;
                self.search_note = "Searching…".into();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || forecast::search(&query))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |result| Message::Found(generation, result),
                );
            }
            Message::UseLocation => {
                self.location_note = None;
                return Task::perform(forecast::current_location(), Message::Located);
            }
            Message::Located(Ok(place)) => return self.update(Message::Pick(place)),
            Message::Located(Err(error)) => self.location_note = Some(error),
            Message::Found(generation, _) if generation != self.search_generation => {}
            Message::Found(_, Ok(places)) => {
                self.search_note = if places.is_empty() { "No places found by that name".into() } else { String::new() };
                self.results = places;
            }
            Message::Found(_, Err(e)) => {
                self.search_note = e;
                self.results.clear();
            }
            Message::Pick(place) => {
                self.search_generation = self.search_generation.wrapping_add(1);
                if !self.prefs.saved_places.iter().any(|saved| forecast::same_place(saved, &place)) {
                    self.prefs.saved_places.insert(0, place.clone());
                    self.prefs.saved_places.truncate(12);
                }
                self.prefs.place = Some(place);
                forecast::save_prefs(&self.prefs);
                self.searching = false;
                self.show_settings = false;
                self.results.clear();
                self.query.clear();
                self.saved = self.prefs.place.as_ref().and_then(|place| forecast::load_saved(place, self.prefs.fahrenheit));
                self.forecast = self.saved.as_ref().and_then(|saved| forecast::parse_saved(saved, self.prefs.hours_to_show).ok());
                self.problem = None;
                return self.refresh();
            }
            Message::SwitchPlace(place) => {
                self.prefs.place = Some(place.clone());
                forecast::save_prefs(&self.prefs);
                self.saved = forecast::load_saved(&place, self.prefs.fahrenheit);
                self.forecast = self.saved.as_ref().and_then(|saved| forecast::parse_saved(saved, self.prefs.hours_to_show).ok());
                self.problem = None;
                self.searching = false;
                self.show_settings = false;
                return self.refresh();
            }
            Message::ForgetPlace(place) => {
                let was_active = self.prefs.place.as_ref().is_some_and(|active| forecast::same_place(active, &place));
                self.prefs.saved_places.retain(|saved| !forecast::same_place(saved, &place));
                forecast::save_prefs(&self.prefs);
                if was_active {
                    if let Some(next) = self.prefs.saved_places.first().cloned() {
                        return self.update(Message::SwitchPlace(next));
                    }
                    self.prefs.place = None;
                    self.saved = None;
                    self.forecast = None;
                    self.searching = true;
                    self.show_settings = false;
                    forecast::save_prefs(&self.prefs);
                    return text_input::focus(search_id());
                }
            }
            Message::ToggleUnits => {
                self.prefs.fahrenheit = !self.prefs.fahrenheit;
                forecast::save_prefs(&self.prefs);
                self.problem = None;
                return self.refresh();
            }
            Message::ToggleAnimations => {
                self.prefs.animations = !self.prefs.animations;
                forecast::save_prefs(&self.prefs);
            }
            Message::ToggleAlerts => {
                self.prefs.alerts_enabled = !self.prefs.alerts_enabled;
                forecast::save_prefs(&self.prefs);
            }
            Message::CycleRefresh => {
                self.prefs.refresh_minutes = match self.prefs.refresh_minutes {
                    0 => 15,
                    15 => 30,
                    30 => 60,
                    60 => 120,
                    _ => 0,
                };
                forecast::save_prefs(&self.prefs);
            }
            Message::CycleHours => {
                self.prefs.hours_to_show = match self.prefs.hours_to_show {
                    24 => 48,
                    48 => 72,
                    _ => 24,
                };
                if let Some(saved) = &self.saved {
                    self.forecast = forecast::parse_saved(saved, self.prefs.hours_to_show).ok();
                }
                forecast::save_prefs(&self.prefs);
            }
            Message::ToggleSettings => self.show_settings = !self.show_settings,
            Message::Focus(focused) => self.focused = focused,
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        // About 30 frames a second while animating in front; 4 a second behind other windows;
        // once a second with animations off (for refreshes).
        let pace = match (self.animations_enabled(), self.focused) {
            (true, true) => Duration::from_millis(33),
            (true, false) => Duration::from_millis(250),
            (false, _) => Duration::from_secs(1),
        };
        let frames = iced::time::every(pace).map(|_| Message::Frame);
        let look = iced::time::every(Duration::from_secs(2)).map(|_| Message::ReloadLook);
        let events = event::listen_with(|ev, _status, _id| match ev {
            event::Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::PointerMoved(position)),
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Message::PointerReleased),
            event::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            event::Event::Window(window::Event::Focused) => Some(Message::Focus(true)),
            event::Event::Window(window::Event::Unfocused) => Some(Message::Focus(false)),
            _ => None,
        });
        Subscription::batch([frames, look, events])
    }

    fn animations_enabled(&self) -> bool {
        self.prefs.animations && self.system_animations
    }

    fn view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let (sky, day) = match (demo_sky(), &self.forecast) {
            (Some(demo), _) => demo,
            (None, Some(f)) => (forecast::sky(f.now.code), f.now.day),
            (None, None) => (forecast::Sky::PartlyCloudy, true),
        };
        let background = canvas(sky::SkyView { sky, day, time: self.time }).width(Length::Fill).height(Length::Fill);

        let header = title_bar(
            look,
            Icon::Cloud,
            "Skaði",
            None,
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let body: Element<'_, Message> = if self.show_settings {
            self.settings_view()
        } else if self.searching {
            self.search_view()
        } else {
            self.forecast_view()
        };
        let content = column![
            header,
            container(body).padding(Padding { top: 0.0, right: 18.0, bottom: 14.0, left: 18.0 }).width(Length::Fill).height(Length::Fill),
        ];

        let grip = container(
            mouse_area(container(icon(Icon::ResizeGrip, 14.0, with_alpha(Color::WHITE, 0.6))).padding(4))
                .on_press(Message::WindowStartResize)
                .interaction(mouse::Interaction::ResizingDiagonallyDown),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End);

        let rim = look.glass_rim(0.16);
        container(stack![background, content, grip])
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| container::Style {
                border: Border { color: rim, width: 1.0, radius: 16.0.into() },
                ..Default::default()
            })
            .into()
    }

    /// A frosted card that reads well over any sky.
    fn card<'a>(&self, inside: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
        container(inside).padding(Padding::from([12, 16])).style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgba(0.04, 0.06, 0.1, 0.42))),
            border: Border { color: Color::from_rgba(1.0, 1.0, 1.0, 0.14), width: 1.0, radius: 14.0.into() },
            ..Default::default()
        })
    }

    fn pill(&self, label: String, on: bool, message: Message) -> Element<'_, Message> {
        button(text(label).size(self.look.sz(12.0)).color(Color::WHITE))
            .padding(Padding::from([6, 12]))
            .style(move |_, status| {
                let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, if on { 0.26 } else if hover { 0.2 } else { 0.1 }))),
                    border: Border { color: Color::from_rgba(1.0, 1.0, 1.0, 0.22), width: 1.0, radius: 10.0.into() },
                    text_color: Color::WHITE,
                    ..Default::default()
                }
            })
            .on_press(message)
            .into()
    }

    fn forecast_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let white = Color::WHITE;
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.72);
        let place = self.prefs.place.clone();
        let name = place.as_ref().map_or(String::new(), |p| p.name.clone());
        let region = place.as_ref().map_or(String::new(), |p| p.region.clone());

        let controls = row![
            self.pill("Change place".into(), false, Message::OpenSearch),
            self.pill(if self.prefs.fahrenheit { "Imperial".into() } else { "Metric".into() }, false, Message::ToggleUnits),
            // Animations, heads-ups and the refresh interval live in Settings: seven pills did not fit.
            self.pill("Settings".into(), false, Message::ToggleSettings),
            button(icon(Icon::Refresh, 14.0, white))
                .padding(Padding::from([6, 9]))
                .style(|_, _| button::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.1))),
                    border: Border { color: Color::from_rgba(1.0, 1.0, 1.0, 0.22), width: 1.0, radius: 10.0.into() },
                    ..Default::default()
                })
                .on_press(Message::Refresh),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let top = row![
            column![text(name).size(look.sz(26.0)).color(white), text(region).size(look.sz(12.5)).color(dim)].spacing(2),
            Space::with_width(Length::Fill),
            controls,
        ]
        .align_y(Alignment::Center);

        let mut places = Row::new().spacing(6);
        for place in &self.prefs.saved_places {
            let current = self.prefs.place.as_ref().is_some_and(|active| forecast::same_place(active, place));
            places = places.push(self.pill(place.name.clone(), current, Message::SwitchPlace(place.clone())));
        }
        let places: Element<'_, Message> = if self.prefs.saved_places.len() > 1 {
            scrollable(places)
                .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(3).scroller_width(3)))
                .width(Length::Fill)
                .into()
        } else {
            Space::with_height(0).into()
        };

        let Some(f) = &self.forecast else {
            let note = match (&self.problem, self.loading) {
                (_, true) => "Getting the forecast…".to_string(),
                (Some(problem), _) => format!("{problem}. It will try again soon."),
                _ => String::new(),
            };
            return column![top, places, Space::with_height(40), self.card(text(note).size(look.sz(14.0)).color(white))]
                .spacing(10)
                .into();
        };

        let unit = f.temperature_unit.as_str();
        let wind_unit = f.wind_unit.as_str();
        let rain_unit = f.precipitation_unit.as_str();
        let pressure_unit = f.pressure_unit.as_str();
        let today = f.days.first();
        let dry_hours: Vec<_> = f.hours.iter().take(12).filter(|h| h.rain_chance.unwrap_or(0.0) < 30.0 && h.code < 80).collect();
        let rain_at = f.hours.iter().find(|h| h.rain_chance.is_some_and(|p| p >= 60.0));
        let outdoor = if dry_hours.len() >= 3 {
            format!("A drier stretch is expected around {}–{}.",
                forecast::hour_label(&dry_hours[0].time, self.clock_24h),
                forecast::hour_label(&dry_hours[dry_hours.len()-1].time, self.clock_24h))
        } else if let Some(hour) = rain_at {
            format!("A higher chance of rain arrives around {}.", forecast::hour_label(&hour.time, self.clock_24h))
        } else { "Check the hourly forecast for changing conditions.".into() };
        let temp_trend = match (f.hours.first(), f.hours.get(5)) {
            (Some(first), Some(later)) if later.temperature - first.temperature >= 3.0 => format!("Warmer later · +{}°", whole(later.temperature-first.temperature)),
            (Some(first), Some(later)) if first.temperature - later.temperature >= 3.0 => format!("Cooler later · −{}°", whole(first.temperature-later.temperature)),
            _ => "Temperature stays fairly steady".into(),
        };
        let daylight = today.map(|d| daylight_duration(&d.sunrise, &d.sunset)).unwrap_or_else(|| "—".into());
        let now = row![
            column![
                text(format!("{}{}", whole(f.now.temperature), unit)).size(look.sz(84.0)).color(white),
                text(forecast::describe(f.now.code)).size(look.sz(18.0)).color(white),
                text(match today {
                    Some(d) => format!("H {}{unit}  L {}{unit}", whole(d.high), whole(d.low)),
                    None => String::new(),
                })
                .size(look.sz(13.0))
                .color(dim),
            ]
            .spacing(0),
            Space::with_width(Length::Fill),
            self.card(
                column![
                    detail(look, "Feels like", format!("{}{unit}", whole(f.now.feels_like))),
                    detail(look, "Humidity", format!("{}%", f.now.humidity.round())),
                    detail(look, "Wind", format!("{} {}", f.now.wind.round(), f.wind_unit)),
                    detail(look, "Wind gust", f.now.wind_gust.map_or_else(|| "—".into(), |v| format!("{} {wind_unit}", v.round()))),
                    detail(look, "Wind direction", f.now.wind_direction.map_or_else(|| "—".into(), |v| format!("{}°", v.round()))),
                    detail(look, "Precipitation", f.now.precipitation.map_or_else(|| "—".into(), |v| format!("{v:.1} {rain_unit}"))),
                    detail(look, "Pressure", f.now.pressure.map_or_else(|| "—".into(), |v| format!("{v:.0} {pressure_unit}"))),
                    detail(look, "UV index", f.now.uv_index.map_or_else(|| "—".into(), |v| format!("{v:.1}"))),
                    detail(look, "Visibility", f.now.visibility.map_or_else(|| "—".into(), |v| format_visibility(v, &f.distance_unit))),
                    detail(look, "Dew point", f.now.dew_point.map_or_else(|| "—".into(), |v| format!("{}{unit}", whole(v)))),
                    detail(
                        look,
                        "Sun",
                        match today {
                            Some(d) => format!(
                                "{} – {}",
                                forecast::hour_label(&d.sunrise, self.clock_24h),
                                forecast::hour_label(&d.sunset, self.clock_24h)
                            ),
                            None => String::new(),
                        }
                    ),
                ]
                .spacing(6)
                .width(Length::Fixed(240.0)),
            ),
        ]
        .align_y(Alignment::End);

        let mut hours = Row::new().spacing(8);
        for (i, h) in f.hours.iter().enumerate() {
            let label = if i == 0 { "Now".to_string() } else { forecast::hour_label(&h.time, self.clock_24h) };
            let rain = h.rain_chance.filter(|chance| *chance >= 20.0).map_or_else(String::new, |chance| format!("{}%", chance.round()));
            let wind = h.wind.map_or_else(String::new, |v| format!("Wind {}", v.round()));
            let uv = h.uv_index.filter(|v| *v >= 3.0).map_or_else(String::new, |v| format!("UV {:.0}", v));
            hours = hours.push(
                self.card(
                    column![
                        text(label).size(look.sz(11.5)).color(dim),
                        weather_icon(h.code, hour_is_day(&h.time, today), 26.0),
                        text(format!("{}{unit}", whole(h.temperature))).size(look.sz(15.0)).color(white),
                        text(rain).size(look.sz(10.5)).color(Color::from_rgb8(150, 200, 255)),
                        text(wind).size(look.sz(9.5)).color(dim),
                        text(uv).size(look.sz(9.5)).color(if h.uv_index.is_some_and(|v| v >= 6.0) { Color::from_rgb8(255, 190, 115) } else { dim }),
                    ]
                    .spacing(4)
                    .align_x(Alignment::Center)
                    .width(Length::Fixed(52.0)),
                )
                .padding(Padding::from([8, 6])),
            );
        }
        let hours = scrollable(hours)
            .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(3).scroller_width(3)))
            .width(Length::Fill);

        let low = f.days.iter().map(|d| d.low).fold(f64::INFINITY, f64::min);
        let high = f.days.iter().map(|d| d.high).fold(f64::NEG_INFINITY, f64::max);
        let mut days = Column::new().spacing(4);
        for (i, d) in f.days.iter().enumerate() {
            let label = if i == 0 { "Today".to_string() } else { forecast::weekday(&d.date).to_string() };
            let rain = d.rain_chance.filter(|chance| *chance >= 20.0).map_or_else(String::new, |chance| format!("{}%", chance.round()));
            let details = [
                d.precipitation.map(|v| format!("Precip {} {rain_unit}", v.round())),
                d.wind_max.map(|v| format!("Wind max {} {wind_unit}", v.round())),
                d.uv_max.map(|v| format!("UV max {v:.0}")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ·  ");
            days = days.push(column![
                row![
                    text(label).size(look.sz(13.0)).color(white).width(Length::Fixed(58.0)),
                    weather_icon(d.code, true, 22.0),
                    text(rain).size(look.sz(11.0)).color(Color::from_rgb8(150, 200, 255)).width(Length::Fixed(40.0)),
                    text(format!("{}{unit}", whole(d.low))).size(look.sz(13.0)).color(dim).width(Length::Fixed(48.0)),
                    range_bar(low, high, d.low, d.high),
                    text(format!("{}{unit}", whole(d.high))).size(look.sz(13.0)).color(white).width(Length::Fixed(48.0)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                text(details).size(look.sz(10.5)).color(dim),
            ].spacing(3));
        }

        let footer = text(self.footer()).size(look.sz(11.0)).color(dim);
        let chart = self.card(
            column![
                text(format!("Temperature and precipitation · next {} hours", self.prefs.hours_to_show)).size(look.sz(12.0)).color(dim),
                canvas(ForecastChart { hours: f.hours.clone() }).width(Length::Fill).height(Length::Fixed(116.0)),
                row![
                    text("Temperature").size(look.sz(10.5)).color(Color::from_rgb8(255, 196, 110)),
                    Space::with_width(Length::Fixed(12.0)),
                    text("Precipitation chance").size(look.sz(10.5)).color(Color::from_rgb8(150, 200, 255)),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(5),
        );
        // The sentence under its heading: beside it, it was squeezed into a narrow column.
        let insight = |label: &'static str, value: String| column![
            text(label).size(look.sz(11.5)).color(dim),
            text(value).size(look.sz(13.0)).color(white),
        ].spacing(3);
        let insights = self.card(column![
            text("Forecast insights").size(look.sz(14.0)).color(white),
            row![
                insight("Next 12 hours", outdoor).width(Length::FillPortion(2)),
                insight("Temperature", temp_trend).width(Length::Fill),
                insight("Daylight today", daylight).width(Length::Fill),
            ].spacing(18),
            text("Based on the forecast model; conditions can change.").size(look.sz(10.5)).color(dim),
        ].spacing(7));
        let air_quality: Element<'_, Message> = if let Some(aq) = &f.air_quality {
            let index = aq.us_aqi.or(aq.european_aqi);
            let index_name = if aq.us_aqi.is_some() { "US AQI" } else { "European AQI" };
            let status = index.map_or("Unavailable", |value| air_quality_status(value, aq.us_aqi.is_none()));
            self.card(column![
                row![
                    text("Air quality forecast").size(look.sz(13.0)).color(white),
                    Space::with_width(Length::Fill),
                    text(index.map_or_else(|| "Unavailable".into(), |v| format!("{index_name} {:.0} · {status}", v)))
                        .size(look.sz(12.0)).color(white),
                ].align_y(Alignment::Center),
                row![
                    air_value("PM2.5", aq.pm25, "µg/m³"),
                    air_value("PM10", aq.pm10, "µg/m³"),
                    air_value("Ozone", aq.ozone, "µg/m³"),
                    air_value("Grass pollen", aq.grass_pollen, "grains/m³"),
                    air_value("Birch pollen", aq.birch_pollen, "grains/m³"),
                    air_value("Ragweed pollen", aq.ragweed_pollen, "grains/m³"),
                ].spacing(16),
                text("Modelled forecast, not a local sensor reading.").size(look.sz(10.5)).color(dim),
            ].spacing(8)).width(Length::Fill).into()
        } else {
            Space::with_height(0).into()
        };
        scrollable(column![
            top,
            places,
            now,
            hours,
            insights,
            chart,
            air_quality,
            self.card(days).width(Length::Fill),
            // Not Length::Fill: content inside a scrollable must not fill the scrolling direction.
            footer,
        ]
        .spacing(12)
        .width(Length::Fill))
        // A scrollbar of its own: floating, it covered the refresh button at the row's end.
        .spacing(8)
        .height(Length::Fill)
        .into()
    }

    fn settings_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let mut saved = Column::new().spacing(6);
        for place in &self.prefs.saved_places {
            let active = self.prefs.place.as_ref().is_some_and(|current| forecast::same_place(current, place));
            saved = saved.push(row![
                self.pill(place.region.clone(), active, Message::SwitchPlace(place.clone())),
                self.pill("Forget".into(), false, Message::ForgetPlace(place.clone())),
            ].spacing(8).align_y(Alignment::Center));
        }
        self.card(
            scrollable(column![
                row![
                    text("Skaði preferences").size(look.sz(20.0)).color(Color::WHITE),
                    Space::with_width(Length::Fill),
                    self.pill("Done".into(), true, Message::ToggleSettings),
                ].align_y(Alignment::Center),
                row![
                    text("Temperature, wind, precipitation and distance units").size(look.sz(12.0)).color(Color::WHITE).width(Length::Fill),
                    self.pill(if self.prefs.fahrenheit { "Imperial".into() } else { "Metric".into() }, false, Message::ToggleUnits),
                ].spacing(10).align_y(Alignment::Center),
                row![
                    text("Automatic forecast refresh").size(look.sz(12.0)).color(Color::WHITE).width(Length::Fill),
                    self.pill(refresh_label(self.prefs.refresh_minutes), false, Message::CycleRefresh),
                ].spacing(10).align_y(Alignment::Center),
                row![
                    text("Hourly forecast range").size(look.sz(12.0)).color(Color::WHITE).width(Length::Fill),
                    self.pill(format!("{} hours", self.prefs.hours_to_show), false, Message::CycleHours),
                ].spacing(10).align_y(Alignment::Center),
                row![
                    text("Forecast heads-up notifications").size(look.sz(12.0)).color(Color::WHITE).width(Length::Fill),
                    self.pill(if self.prefs.alerts_enabled { "On".into() } else { "Off".into() }, self.prefs.alerts_enabled, Message::ToggleAlerts),
                ].spacing(10).align_y(Alignment::Center),
                text("Notices use the forecast for the next six hours; they are not official weather warnings and only run while Skaði is open.")
                    .size(look.sz(11.0)).color(Color::from_rgba(1.0, 1.0, 1.0, 0.72)),
                row![
                    text("Animated sky").size(look.sz(12.0)).color(Color::WHITE).width(Length::Fill),
                    self.pill(if self.prefs.animations { "On".into() } else { "Off".into() }, self.prefs.animations, Message::ToggleAnimations),
                ].spacing(10).align_y(Alignment::Center),
                text(if self.system_animations { "Skaði also follows the desktop reduced-motion setting." } else { "Desktop reduced motion is enabled, so weather animation stays off." })
                    .size(look.sz(11.0)).color(Color::from_rgba(1.0, 1.0, 1.0, 0.72)),
                row![
                    text("Saved places").size(look.sz(15.0)).color(Color::WHITE),
                    Space::with_width(Length::Fill),
                    self.pill("Add a place".into(), false, Message::OpenSearch),
                    self.pill("Use current location".into(), false, Message::UseLocation),
                ].spacing(8).align_y(Alignment::Center),
                text("Current location requests approximate, city-level access through GeoClue. Skaði sends the resulting coordinates to Open-Meteo for the forecast.")
                    .size(look.sz(11.0)).color(Color::from_rgba(1.0, 1.0, 1.0, 0.72)),
                text(self.location_note.clone().unwrap_or_default()).size(look.sz(11.0)).color(Color::from_rgb8(255, 190, 150)),
                saved,
            ].spacing(12).padding(Padding::from([12, 8])))
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn footer(&self) -> String {
        let source = "Weather and air quality: Open-Meteo.com";
        let Some(saved) = &self.saved else { return source.into() };
        let minutes = forecast::now_seconds().saturating_sub(saved.fetched) / 60;
        let age = match minutes {
            0 => "just now".to_string(),
            1 => "1 minute ago".to_string(),
            m if m < 60 => format!("{m} minutes ago"),
            m if m < 120 => "1 hour ago".to_string(),
            m if m < 48 * 60 => format!("{} hours ago", m / 60),
            m => format!("{} days ago", m / (24 * 60)),
        };
        match (&self.problem, self.loading) {
            (_, true) => format!("Updating…  ·  {source}"),
            (Some(_), _) => format!("No connection: showing the forecast from {age}  ·  {source}"),
            _ => format!("Updated {age}  ·  {source}"),
        }
    }

    fn search_view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let white = Color::WHITE;
        let l_input = look.clone();
        let mut list = Column::new().spacing(4);
        for place in &self.results {
            let p = place.clone();
            list = list.push(
                button(text(place.region.clone()).size(look.sz(13.5)).color(white))
                    .width(Length::Fill)
                    .padding(Padding::from([8, 12]))
                    .style(move |_, status| button::Style {
                        background: Some(Background::Color(Color::from_rgba(
                            1.0,
                            1.0,
                            1.0,
                            if matches!(status, button::Status::Hovered) { 0.16 } else { 0.0 },
                        ))),
                        border: Border { radius: 10.0.into(), ..Default::default() },
                        text_color: white,
                        ..Default::default()
                    })
                    .on_press(Message::Pick(p)),
            );
        }
        let mut panel = column![
            text("Where would you like the weather for?").size(look.sz(20.0)).color(white),
            row![
                text_input("City or town", &self.query)
                    .id(search_id())
                    .on_input(Message::SearchChanged)
                    .on_submit(Message::Search)
                    .size(look.sz(14.0))
                    .padding(Padding::from([9, 12]))
                    .style(move |_, s| l_input.input_style(s)),
                self.pill("Search".into(), false, Message::Search),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(self.search_note.clone()).size(look.sz(12.0)).color(Color::from_rgba(1.0, 1.0, 1.0, 0.75)),
            scrollable(list).height(Length::Fill),
            text("Places are looked up with Open-Meteo. Nothing else about you is sent.")
                .size(look.sz(11.0))
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.6)),
        ]
        .spacing(10);
        if !self.prefs.saved_places.is_empty() {
            let mut quick = Row::new().spacing(6);
            for place in &self.prefs.saved_places {
                quick = quick.push(self.pill(place.name.clone(), false, Message::SwitchPlace(place.clone())));
            }
            panel = column![
                text("Saved places").size(look.sz(13.0)).color(white),
                scrollable(quick).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(3).scroller_width(3))),
                panel,
            ].spacing(8);
        }
        if self.prefs.place.is_some() {
            panel = panel.push(self.pill("Cancel".into(), false, Message::CloseSearch));
        }
        container(self.card(panel).width(Length::Fixed(520.0)).height(Length::Fill))
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .padding(Padding { top: 20.0, right: 0.0, bottom: 20.0, left: 0.0 })
            .into()
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn app_style(&self, _theme: &iced::Theme) -> iced::application::Appearance {
        iced::application::Appearance { background_color: Color::TRANSPARENT, text_color: Color::WHITE }
    }
}

/// For trying the skies: `SKADI_DEMO=rain` (or clear, clear-night, cloudy, fog, drizzle, snow,
/// thunder, partly, partly-night) shows that sky whatever the weather.
fn demo_sky() -> Option<(forecast::Sky, bool)> {
    use forecast::Sky;
    let wanted = std::env::var("SKADI_DEMO").ok()?;
    Some(match wanted.as_str() {
        "clear" => (Sky::Clear, true),
        "clear-night" => (Sky::Clear, false),
        "partly" => (Sky::PartlyCloudy, true),
        "partly-night" => (Sky::PartlyCloudy, false),
        "cloudy" => (Sky::Cloudy, true),
        "fog" => (Sky::Fog, true),
        "drizzle" => (Sky::Drizzle, true),
        "rain" => (Sky::Rain, true),
        "snow" => (Sky::Snow, true),
        "thunder" => (Sky::Thunder, false),
        _ => return None,
    })
}

fn detail<'a>(look: &Look, label: &'static str, value: String) -> Element<'a, Message> {
    row![
        text(label).size(look.sz(12.5)).color(Color::from_rgba(1.0, 1.0, 1.0, 0.7)),
        Space::with_width(Length::Fill),
        text(value).size(look.sz(12.5)).color(Color::WHITE),
    ]
    .into()
}

fn daylight_duration(sunrise: &str, sunset: &str) -> String {
    let minutes = |time: &str| {
        let (hour, minute) = time.split_once(':')?;
        Some(hour.parse::<i32>().ok()? * 60 + minute.parse::<i32>().ok()?)
    };
    match (minutes(sunrise), minutes(sunset)) {
        (Some(start), Some(end)) if end >= start => {
            let duration = end - start;
            format!("{}h {}m", duration / 60, duration % 60)
        }
        _ => "—".into(),
    }
}

fn air_value<'a>(label: &'static str, value: Option<f64>, unit: &'static str) -> Element<'a, Message> {
    column![
        text(label).size(10.5).color(Color::from_rgba(1.0, 1.0, 1.0, 0.68)),
        text(value.map_or_else(|| "—".into(), |v| format!("{v:.1} {unit}"))).size(11.5).color(Color::WHITE),
    ]
    .spacing(2)
    .into()
}

fn air_quality_status(aqi: f64, european_scale: bool) -> &'static str {
    let value = aqi.round() as u16;
    if european_scale {
        match value {
            0..=20 => "Good",
            21..=40 => "Fair",
            41..=60 => "Moderate",
            61..=80 => "Poor",
            81..=100 => "Very poor",
            _ => "Extremely poor",
        }
    } else {
        match value {
            0..=50 => "Good",
            51..=100 => "Moderate",
            101..=150 => "Unhealthy for sensitive groups",
            151..=200 => "Unhealthy",
            201..=300 => "Very unhealthy",
            _ => "Hazardous",
        }
    }
}

fn refresh_label(minutes: u16) -> String {
    match minutes {
        0 => "Refresh: manual".into(),
        60 => "Refresh: 1 hour".into(),
        120 => "Refresh: 2 hours".into(),
        _ => format!("Refresh: {minutes} min"),
    }
}

/// Open-Meteo sends visibility in metres, or in feet once Fahrenheit units are asked for.
fn format_visibility(value: f64, unit: &str) -> String {
    if unit == "ft" { format!("{:.1} mi", value / 5280.0) } else { format!("{:.1} km", value / 1000.0) }
}

struct ForecastChart {
    hours: Vec<forecast::Hour>,
}

impl canvas::Program<Message> for ForecastChart {
    type State = ();

    fn draw(&self, _state: &(), renderer: &iced::Renderer, _theme: &iced::Theme, bounds: iced::Rectangle, _cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        if self.hours.len() < 2 { return vec![frame.into_geometry()]; }
        let width = bounds.width.max(1.0);
        let height = bounds.height.max(1.0);
        let min = self.hours.iter().map(|hour| hour.temperature).fold(f64::INFINITY, f64::min);
        let max = self.hours.iter().map(|hour| hour.temperature).fold(f64::NEG_INFINITY, f64::max);
        let span = (max - min).max(1.0);
        let points: Vec<Point> = self.hours.iter().enumerate().map(|(index, hour)| {
            let x = 8.0 + (width - 16.0) * index as f32 / (self.hours.len() - 1) as f32;
            let y = height - 8.0 - ((hour.temperature - min) / span) as f32 * (height - 24.0);
            Point::new(x, y)
        }).collect();
        for (index, hour) in self.hours.iter().enumerate() {
            if let Some(chance) = hour.rain_chance {
                let cell_width = (width - 16.0) / self.hours.len() as f32;
                let x = 8.0 + cell_width * index as f32;
                let bar_height = (chance.clamp(0.0, 100.0) as f32 / 100.0) * (height - 20.0) * 0.62;
                if bar_height <= 0.0 {
                    continue;
                }
                frame.fill_rectangle(
                    Point::new(x, height - bar_height),
                    Size::new(cell_width.max(2.0), bar_height),
                    Color::from_rgba8(115, 180, 240, 0.38),
                );
                frame.stroke(
                    &canvas::Path::line(Point::new(x, height - bar_height), Point::new(x + cell_width, height - bar_height)),
                    canvas::Stroke::default().with_color(Color::from_rgba8(170, 210, 255, 0.75)).with_width(1.0),
                );
            }
        }
        let line = canvas::Path::new(|path| {
            if let Some(first) = points.first() {
                path.move_to(*first);
                for point in points.iter().skip(1) { path.line_to(*point); }
            }
        });
        frame.stroke(&line, canvas::Stroke::default().with_color(Color::from_rgb8(255, 196, 110)).with_width(2.4));
        for point in points {
            frame.fill(&canvas::Path::circle(point, 4.0), Color::from_rgba8(24, 43, 62, 0.95));
            frame.fill(&canvas::Path::circle(point, 2.8), Color::from_rgb8(255, 235, 190));
        }
        vec![frame.into_geometry()]
    }
}

/// Whether an hour (`15:00`) is between today's sunrise and sunset.
fn hour_is_day(time: &str, today: Option<&forecast::Day>) -> bool {
    match today {
        Some(d) if !d.sunrise.is_empty() && !d.sunset.is_empty() => time >= d.sunrise.as_str() && time < d.sunset.as_str(),
        _ => ("06:00".."20:00").contains(&time),
    }
}

/// The week's lows-to-highs as a bar, with this day's range lit.
fn range_bar<'a>(low: f64, high: f64, day_low: f64, day_high: f64) -> Element<'a, Message> {
    let span = (high - low).max(1.0);
    let before = (((day_low - low) / span) * 100.0).round().clamp(0.0, 96.0) as u16;
    let lit = (((day_high - day_low) / span) * 100.0).round().clamp(4.0, 100.0) as u16;
    let after = 100u16.saturating_sub(before.saturating_add(lit));
    let track = |portion: u16| Space::with_width(Length::FillPortion(portion.max(1)));
    let bar = container(Space::with_height(5))
        .width(Length::FillPortion(lit))
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb8(255, 196, 110))),
            border: Border { radius: 3.0.into(), ..Default::default() },
            ..Default::default()
        });
    container(row![track(before), bar, track(after)].align_y(Alignment::Center))
        .width(Length::Fill)
        .padding(Padding::from([0, 2]))
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.14))),
            border: Border { radius: 3.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

/// A small picture for a weather code.
fn weather_icon<'a>(code: u8, day: bool, size: f32) -> Element<'a, Message> {
    use forecast::Sky;
    let head = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"#;
    let sun = r##"<circle cx="12" cy="12" r="4.2" fill="#FFD27A" stroke="#FFD27A"/><g stroke="#FFD27A"><line x1="12" y1="2.5" x2="12" y2="4.5"/><line x1="12" y1="19.5" x2="12" y2="21.5"/><line x1="2.5" y1="12" x2="4.5" y2="12"/><line x1="19.5" y1="12" x2="21.5" y2="12"/><line x1="5.3" y1="5.3" x2="6.7" y2="6.7"/><line x1="17.3" y1="17.3" x2="18.7" y2="18.7"/><line x1="5.3" y1="18.7" x2="6.7" y2="17.3"/><line x1="17.3" y1="6.7" x2="18.7" y2="5.3"/></g>"##;
    let moon = r##"<path d="M19 14.5A7.5 7.5 0 0 1 9.5 5a7.5 7.5 0 1 0 9.5 9.5z" fill="#E4E9F6" stroke="#E4E9F6"/>"##;
    let small_sun = r##"<circle cx="8" cy="8" r="3.4" fill="#FFD27A" stroke="#FFD27A"/>"##;
    let small_moon = r##"<path d="M11 9.5A4.6 4.6 0 0 1 5.6 4a4.6 4.6 0 1 0 5.4 5.5z" fill="#E4E9F6" stroke="#E4E9F6"/>"##;
    let cloud = r##"<path d="M7 18.5h10a3.8 3.8 0 0 0 .5-7.56A5.6 5.6 0 0 0 6.6 9.6 4.4 4.4 0 0 0 7 18.5z" fill="#F2F5FA" stroke="#F2F5FA"/>"##;
    let grey_cloud = r##"<path d="M7 15h10a3.8 3.8 0 0 0 .5-7.56A5.6 5.6 0 0 0 6.6 6.1 4.4 4.4 0 0 0 7 15z" fill="#C9D0DB" stroke="#C9D0DB"/>"##;
    let rain = r##"<g stroke="#8CC4FF"><line x1="8" y1="17.5" x2="7" y2="21"/><line x1="12" y1="17.5" x2="11" y2="21"/><line x1="16" y1="17.5" x2="15" y2="21"/></g>"##;
    let drizzle = r##"<g stroke="#8CC4FF"><line x1="9" y1="18" x2="8.6" y2="19.6"/><line x1="15" y1="18" x2="14.6" y2="19.6"/></g>"##;
    let snow = r##"<g fill="#FFFFFF" stroke="none"><circle cx="8" cy="19" r="1.2"/><circle cx="12" cy="21" r="1.2"/><circle cx="16" cy="19" r="1.2"/></g>"##;
    let bolt = r##"<path d="M13 15l-3 4.5h3l-2 3.5" stroke="#FFE066" stroke-width="2"/>"##;
    let fog = r##"<g stroke="#E4E8EE"><line x1="4" y1="10" x2="20" y2="10"/><line x1="3" y1="14" x2="18" y2="14"/><line x1="6" y1="18" x2="21" y2="18"/></g>"##;
    let body = match forecast::sky(code) {
        Sky::Clear => (if day { sun } else { moon }).to_string(),
        Sky::PartlyCloudy => format!("{}{cloud}", if day { small_sun } else { small_moon }),
        Sky::Cloudy => cloud.to_string(),
        Sky::Fog => fog.to_string(),
        Sky::Drizzle => format!("{grey_cloud}{drizzle}"),
        Sky::Rain => format!("{grey_cloud}{rain}"),
        Sky::Snow => format!("{grey_cloud}{snow}"),
        Sky::Thunder => format!("{grey_cloud}{bolt}"),
    };
    svg(svg::Handle::from_memory(format!("{head}{body}</svg>").into_bytes()))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

fn main() -> iced::Result {
    iced::application("Skaði — ValkyrieOS Weather", Skadi::update, Skadi::view)
        .subscription(Skadi::subscription)
        .theme(Skadi::theme)
        .style(Skadi::app_style)
        .antialiasing(true)
        .window(window::Settings {
            size: Size::new(980.0, 700.0),
            min_size: Some(Size::new(640.0, 480.0)),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run_with(Skadi::new)
}

/// A whole number for display, without "-0" for small minus values (`as` turns -0.0 into 0).
fn whole(value: f64) -> i64 {
    value.round() as i64
}

#[cfg(test)]
mod tests {
    use super::whole;

    #[test]
    fn no_minus_zero() {
        assert_eq!(format!("{}°", whole(-0.3)), "0°");
        assert_eq!(whole(-0.6), -1);
        assert_eq!(whole(2.5), 3);
    }
}

#[cfg(test)]
mod visibility_tests {
    use super::format_visibility;

    #[test]
    fn visibility_follows_the_unit_open_meteo_sent() {
        assert_eq!(format_visibility(24140.0, "m"), "24.1 km");
        assert_eq!(format_visibility(79200.0, "ft"), "15.0 mi");
    }
}
