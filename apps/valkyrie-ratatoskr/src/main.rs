//! Ratatoskr: the ValkyrieOS browser powered by the original Vefr engine.
mod fetch;

use std::collections::{HashMap, HashSet};

use iced::{
    border::Radius,
    event, font, keyboard, mouse,
    widget::{
        button, checkbox, column, container, image as iced_image, mouse_area, rich_text, row,
        scrollable, span, stack, text, text_input, Space,
    },
    window, Alignment, Background, Border, Color, Element, Font, Length, Padding, Point, Size,
    Subscription, Task,
};
use valkyrie_theme::{icon, title_bar, with_alpha, Icon, Look};

use crate::fetch::{ImageData, Method, PageRequest, Session};
use vefr_engine as engine;
use vefr_engine::{BlockKind, Document, FieldKind, FormMethod, FormSpec};

const APP_ID: &str = "org.valkyrieos.Ratatoskr";
const HOME: &str = "ratatoskr://home";
const WELCOME: &str = "<title>Welcome to Ratatoskr</title><h1>Ratatoskr</h1><p>Powered by Vefr, ValkyrieOS's original experimental browser engine.</p><h2>First steps</h2><p>Enter an HTTP or HTTPS address above, or open <a href='https://example.org'>example.org</a> to try a simple page.</p><h2>What works today</h2><p>Text pages, links, images, basic forms, and temporary session cookies.</p><p>Modern JavaScript sites and account sign-in are still unreliable. Use Firefox for sensitive accounts.</p>";

#[derive(Debug, Clone)]
enum Message {
    Address(String),
    Go,
    Link(String),
    Back,
    Forward,
    Reload,
    Home,
    Loaded(u64, Result<LoadedPage, String>),
    ImageLoaded(u64, String, Result<ImageData, String>),
    FormValue(usize, usize, String),
    FormCheck(usize, usize, bool),
    FormSubmit(usize),
    ToggleDarkPage,
    ReloadLook,
    PointerMoved(Point),
    PointerReleased,
    WindowResized(Size),
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowStartResize,
    WindowClose,
    Key(keyboard::Key, keyboard::Modifiers),
}

#[derive(Debug, Clone)]
struct LoadedPage {
    final_url: String,
    document: Document,
}

struct Browser {
    look: Look,
    dark_page: bool,
    window_size: Size,
    cursor_pos: Point,
    resizing: Option<(Point, Size)>,
    address: String,
    history: Vec<String>,
    cursor: usize,
    document: Document,
    status: String,
    loading: bool,
    generation: u64,
    images: HashMap<String, Result<ImageData, String>>,
    form_values: HashMap<(usize, usize), String>,
    form_checks: HashSet<(usize, usize)>,
    session: Option<Session>,
}

impl Browser {
    fn new() -> (Self, Task<Message>) {
        let start = std::env::args().nth(1).unwrap_or_else(|| HOME.into());
        let mut app = Self {
            look: Look::load(),
            dark_page: true,
            window_size: Size::new(1100.0, 760.0),
            cursor_pos: Point::ORIGIN,
            resizing: None,
            address: String::new(),
            history: Vec::new(),
            cursor: 0,
            document: Document::default(),
            status: "Ready".into(),
            loading: false,
            generation: 0,
            images: HashMap::new(),
            form_values: HashMap::new(),
            form_checks: HashSet::new(),
            session: Session::new().ok(),
        };
        let task = app.navigate(start, false);
        (app, task)
    }

    fn navigate(&mut self, input: String, from_history: bool) -> Task<Message> {
        let Some(url) = (if input.trim() == HOME {
            Some(HOME.to_string())
        } else {
            engine::normalize_url(&input)
        }) else {
            self.status = "Enter an HTTP or HTTPS address.".into();
            return Task::none();
        };
        self.navigate_request(
            PageRequest {
                url,
                method: Method::Get,
            },
            from_history,
        )
    }

    fn navigate_request(&mut self, request: PageRequest, from_history: bool) -> Task<Message> {
        let url = request.url.clone();
        if !from_history {
            self.history.truncate(self.cursor.saturating_add(1));
            self.history.push(url.clone());
            self.cursor = self.history.len() - 1;
        }
        self.address = url.clone();
        if url == HOME {
            self.generation = self.generation.wrapping_add(1);
            self.document = engine::parse(WELCOME, "https://example.org/");
            self.images.clear();
            self.form_values.clear();
            self.form_checks.clear();
            self.loading = false;
            self.status = "Local welcome page".into();
            return scrollable::snap_to(
                scrollable::Id::new("ratatoskr-page"),
                scrollable::RelativeOffset::START,
            );
        }
        self.loading = true;
        self.status = format!("Loading {url}…");
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let session = self.session.clone();
        let load = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let page = fetch::page(&request, session.as_ref())?;
                    Ok::<_, String>(LoadedPage {
                        final_url: page.final_url.clone(),
                        document: engine::parse(&page.html, &page.final_url),
                    })
                })
                .await
                .unwrap_or_else(|_| Err("The page loader stopped unexpectedly.".into()))
            },
            move |result| Message::Loaded(generation, result),
        );
        Task::batch([
            load,
            scrollable::snap_to(
                scrollable::Id::new("ratatoskr-page"),
                scrollable::RelativeOffset::START,
            ),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Address(value) => {
                self.address = value;
                Task::none()
            }
            Message::Go => self.navigate(self.address.clone(), false),
            Message::Link(url) => {
                if url.contains('#') && url.split('#').next() == self.address.split('#').next() {
                    self.address = url;
                    Task::none()
                } else {
                    self.navigate(url, false)
                }
            }
            Message::Home => self.navigate(HOME.into(), false),
            Message::Back if self.cursor > 0 => {
                self.cursor -= 1;
                self.navigate(self.history[self.cursor].clone(), true)
            }
            Message::Forward if self.cursor + 1 < self.history.len() => {
                self.cursor += 1;
                self.navigate(self.history[self.cursor].clone(), true)
            }
            Message::Reload => self.navigate(
                self.history
                    .get(self.cursor)
                    .cloned()
                    .unwrap_or_else(|| HOME.into()),
                true,
            ),
            Message::Loaded(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.loading = false;
                match result {
                    Ok(page) => {
                        self.address = page.final_url.clone();
                        if let Some(entry) = self.history.get_mut(self.cursor) {
                            *entry = page.final_url;
                        }
                        self.status = format!(
                            "{} · {} blocks{}{}",
                            if page.document.title.is_empty() {
                                "Page"
                            } else {
                                &page.document.title
                            },
                            page.document.blocks.len(),
                            if page.document.scripts_handled > 0 {
                                format!(
                                    " · {} literal script statements",
                                    page.document.scripts_handled
                                )
                            } else {
                                String::new()
                            },
                            if page.document.scripts_skipped > 0 {
                                format!(
                                    " · {} unsupported script statements",
                                    page.document.scripts_skipped
                                )
                            } else {
                                String::new()
                            }
                        );
                        self.document = page.document;
                        self.images.clear();
                        self.form_values.clear();
                        self.form_checks.clear();
                        for block in &self.document.blocks {
                            if let BlockKind::Form(form) = &block.kind {
                                for (index, field) in form.fields.iter().enumerate() {
                                    if field.checked {
                                        self.form_checks.insert((form.id, index));
                                    }
                                }
                            }
                        }
                        let mut tasks = Vec::new();
                        let mut seen = HashSet::new();
                        for block in &self.document.blocks {
                            if let BlockKind::Image(spec) = &block.kind {
                                if seen.insert(spec.src.clone()) && seen.len() <= 24 {
                                    let src = spec.src.clone();
                                    let session = if origin(&src) == origin(&self.address) {
                                        self.session.clone()
                                    } else {
                                        None
                                    };
                                    tasks.push(Task::perform(
                                        async move {
                                            tokio::task::spawn_blocking(move || {
                                                fetch::image(&src, session.as_ref())
                                            })
                                            .await
                                            .unwrap_or_else(|_| Err("Image loader stopped.".into()))
                                        },
                                        {
                                            let src = spec.src.clone();
                                            move |result| {
                                                Message::ImageLoaded(
                                                    generation,
                                                    src.clone(),
                                                    result,
                                                )
                                            }
                                        },
                                    ));
                                }
                            }
                        }
                        return Task::batch(tasks);
                    }
                    Err(problem) => {
                        self.status = problem.clone();
                        self.document = engine::parse(
                            &format!(
                                "<h1>Could not load page</h1><p>{}</p>",
                                escape_html(&problem)
                            ),
                            &self.address,
                        );
                    }
                }
                Task::none()
            }
            Message::ImageLoaded(generation, src, result) => {
                if generation == self.generation {
                    self.images.insert(src, result);
                }
                Task::none()
            }
            Message::FormValue(form, field, value) => {
                self.form_values.insert((form, field), value);
                Task::none()
            }
            Message::FormCheck(form, field, checked) => {
                if checked {
                    self.form_checks.insert((form, field));
                } else {
                    self.form_checks.remove(&(form, field));
                }
                Task::none()
            }
            Message::FormSubmit(id) => self.submit_form(id),
            Message::ToggleDarkPage => {
                self.dark_page = !self.dark_page;
                Task::none()
            }
            Message::ReloadLook => {
                self.look = Look::load();
                Task::none()
            }
            Message::PointerMoved(p) => {
                self.cursor_pos = p;
                if let Some((start, size)) = self.resizing {
                    let next = Size::new(
                        (size.width + p.x - start.x).max(640.0),
                        (size.height + p.y - start.y).max(480.0),
                    );
                    self.window_size = next;
                    return window::get_latest().and_then(move |id| window::resize(id, next));
                }
                Task::none()
            }
            Message::PointerReleased => {
                self.resizing = None;
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_size = size;
                Task::none()
            }
            Message::WindowDrag => window::get_latest().and_then(window::drag),
            Message::WindowMinimize => window::get_latest().and_then(|id| window::minimize(id, true)),
            Message::WindowToggleMaximize => window::get_latest().and_then(window::toggle_maximize),
            Message::WindowStartResize => {
                self.resizing = Some((self.cursor_pos, self.window_size));
                Task::none()
            }
            Message::WindowClose => window::get_latest().and_then(window::close),
            Message::Key(key, mods) => {
                if mods.control() {
                    match key.as_ref() {
                        keyboard::Key::Character("r") => return self.update(Message::Reload),
                        keyboard::Key::Character("l") => {
                            return text_input::focus("ratatoskr-address")
                        }
                        keyboard::Key::Character("q") => return self.update(Message::WindowClose),
                        _ => {}
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let look = iced::time::every(std::time::Duration::from_secs(2)).map(|_| Message::ReloadLook);
        let events = event::listen_with(|ev, _status, _id| match ev {
            event::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Some(Message::PointerMoved(position))
            }
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                Some(Message::PointerReleased)
            }
            event::Event::Window(window::Event::Resized(size)) => Some(Message::WindowResized(size)),
            event::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                Some(Message::Key(key, modifiers))
            }
            _ => None,
        });
        Subscription::batch([look, events])
    }

    fn submit_form(&mut self, id: usize) -> Task<Message> {
        let Some(form) = self
            .document
            .blocks
            .iter()
            .find_map(|block| match &block.kind {
                BlockKind::Form(form) if form.id == id => Some(form.clone()),
                _ => None,
            })
        else {
            return Task::none();
        };
        if !form
            .enctype
            .starts_with("application/x-www-form-urlencoded")
        {
            self.status = "This form's encoding is not supported yet.".into();
            return Task::none();
        }
        let has_password = form.fields.iter().any(|f| f.kind == FieldKind::Password);
        if has_password
            && (form.method != FormMethod::Post
                || !form.action.starts_with("https://")
                || origin(&form.action) != origin(&self.address)
                || self.session.is_none())
        {
            self.status =
                "Password forms require same-site HTTPS POST and an active cookie session.".into();
            return Task::none();
        }
        if form.method == FormMethod::Post && origin(&form.action) != origin(&self.address) {
            self.status = "Cross-site POST forms are not supported yet.".into();
            return Task::none();
        }
        let mut pairs = Vec::new();
        for (index, field) in form.fields.iter().enumerate() {
            if field.kind == FieldKind::Checkbox && !self.form_checks.contains(&(id, index)) {
                if field.required {
                    self.status = format!("Check {} before submitting.", field.label);
                    return Task::none();
                }
                continue;
            }
            let value = self
                .form_values
                .get(&(id, index))
                .cloned()
                .unwrap_or_else(|| field.value.clone());
            if field.required && value.trim().is_empty() {
                self.status = format!("Fill in {} before submitting.", field.label);
                return Task::none();
            }
            if field.kind == FieldKind::Email && !value.is_empty() && !value.contains('@') {
                self.status = format!("Enter a valid email address for {}.", field.label);
                return Task::none();
            }
            pairs.push((
                field.name.clone(),
                if field.kind == FieldKind::Checkbox && value.is_empty() {
                    "on".into()
                } else {
                    value
                },
            ));
        }
        let body = pairs
            .iter()
            .map(|(k, v)| format!("{}={}", form_encode(k), form_encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        let request = match form.method {
            FormMethod::Get => PageRequest {
                url: append_query(&form.action, &body),
                method: Method::Get,
            },
            FormMethod::Post => PageRequest {
                url: form.action,
                method: Method::Post(body.into_bytes()),
            },
        };
        self.navigate_request(request, false)
    }

    fn view(&self) -> Element<'_, Message> {
        let look = &self.look;
        let muted = look.dim;
        let subtitle = if self.document.title.is_empty() {
            Some("Vefr")
        } else {
            Some(self.document.title.as_str())
        };
        let header = title_bar(
            look,
            Icon::Globe,
            "Ratatoskr",
            subtitle,
            Message::WindowDrag,
            Message::WindowMinimize,
            Message::WindowToggleMaximize,
            Message::WindowClose,
        );

        let is_https = self.address.starts_with("https://");
        let is_home = self.address.trim() == HOME;
        let scheme_icon = if is_https {
            icon(Icon::Lock, 14.0, look.success)
        } else {
            icon(Icon::Globe, 14.0, if is_home { look.accent } else { look.dim })
        };

        let look_input = look.clone();
        let look_go = look.clone();
        let look_bar = look.clone();
        let look_mode = look.clone();
        let dark_page = self.dark_page;

        let address_bar = container(
            row![
                scheme_icon,
                text_input("Enter a web address", &self.address)
                    .id("ratatoskr-address")
                    .on_input(Message::Address)
                    .on_submit(Message::Go)
                    .padding([8, 10])
                    .size(look.sz(14.0))
                    .width(Length::Fill)
                    .style(move |_, s| look_input.input_style(s)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([0, 6])
        .width(Length::Fill);

        let toolbar = container(
            row![
                nav_button(look, Icon::Back, self.cursor > 0, Message::Back),
                nav_button(
                    look,
                    Icon::Forward,
                    self.cursor + 1 < self.history.len(),
                    Message::Forward,
                ),
                nav_button(look, Icon::Refresh, true, Message::Reload),
                nav_button(look, Icon::Home, true, Message::Home),
                address_bar,
                button(text("Go").size(look.sz(13.0)))
                    .on_press(Message::Go)
                    .padding([8, 16])
                    .style(move |_, s| look_go.primary_button(s)),
                button(icon(
                    Icon::Moon,
                    14.0,
                    if dark_page { look.accent } else { look.dim },
                ))
                .on_press(Message::ToggleDarkPage)
                .padding([8, 10])
                .style(move |_, s| look_mode.glass_button(dark_page, s)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| look_bar.glass_card(12.0, 0.72));

        let page_bg = if self.dark_page {
            with_alpha(look.panel, 0.90)
        } else {
            Color::from_rgb8(236, 239, 244)
        };
        let page_fg = if self.dark_page {
            look.text
        } else {
            Color::from_rgb8(46, 52, 64)
        };
        let link_color = if self.dark_page {
            look.accent
        } else {
            Color::from_rgb8(59, 110, 165)
        };
        let page_dim = if self.dark_page {
            look.dim
        } else {
            Color::from_rgb8(92, 103, 120)
        };

        let mut content = column![].spacing(10).width(Length::Fill);
        if self.document.blocks.is_empty() && self.loading {
            content = content.push(text("Opening page…").size(look.sz(18.0)).color(page_dim));
        }
        for block in &self.document.blocks {
            if let BlockKind::Image(spec) = &block.kind {
                let image_view: Element<'_, Message> = match self.images.get(&spec.src) {
                    Some(Ok(data)) => {
                        let scale = (760.0 / data.width as f32)
                            .min(440.0 / data.height as f32)
                            .min(1.0);
                        let shown = iced_image(data.handle.clone())
                            .width(Length::Fixed(data.width as f32 * scale))
                            .height(Length::Fixed(data.height as f32 * scale));
                        if let Some(url) = &spec.href {
                            let l = look.clone();
                            button(shown)
                                .on_press(Message::Link(url.clone()))
                                .padding(0)
                                .style(move |_, s| l.ghost_button(false, s))
                                .into()
                        } else {
                            shown.into()
                        }
                    }
                    Some(Err(problem)) => text(format!("[{} — {}]", spec.alt, problem))
                        .size(look.sz(13.0))
                        .color(page_dim)
                        .into(),
                    None => text(format!("[Loading image: {}]", spec.alt))
                        .size(look.sz(13.0))
                        .color(page_dim)
                        .into(),
                };
                content = content.push(image_view);
                continue;
            }
            if let BlockKind::Form(form) = &block.kind {
                content = content.push(self.form_view(form));
                continue;
            }
            let size = look.sz(match &block.kind {
                BlockKind::Heading(1) => 30.0,
                BlockKind::Heading(2) => 24.0,
                BlockKind::Heading(3) => 20.0,
                BlockKind::Heading(_) => 18.0,
                _ => 15.0,
            });
            let mut spans = Vec::with_capacity(block.runs.len());
            for run in &block.runs {
                let mut piece = span(run.text.clone());
                if let Some(url) = &run.href {
                    piece = piece.link(url.clone()).underline(true).color(link_color);
                } else if let Some([r, g, b]) = run.color {
                    if !self.dark_page {
                        piece = piece.color(Color::from_rgb8(r, g, b));
                    } else {
                        let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
                        piece = piece.color(if luma < 90.0 {
                            page_fg
                        } else {
                            Color::from_rgb8(r, g, b)
                        });
                    }
                }
                if run.bold || matches!(&block.kind, BlockKind::Heading(_)) {
                    piece = piece.font(Font {
                        weight: font::Weight::Bold,
                        ..Font::with_name("Inter")
                    });
                }
                if run.italic || block.kind == BlockKind::Quote {
                    piece = piece.font(Font {
                        style: font::Style::Italic,
                        ..Font::with_name("Inter")
                    });
                }
                spans.push(piece);
            }
            let element: Element<'_, String> =
                rich_text(spans).size(size).width(Length::Fill).into();
            let element = element.map(Message::Link);
            let block_view = container(element).width(Length::Fill).padding(
                if matches!(&block.kind, BlockKind::Heading(_)) {
                    Padding { top: 10.0, right: 0.0, bottom: 4.0, left: 0.0 }
                } else {
                    Padding::from([3.0, 0.0])
                },
            );
            content = content.push(block_view);
        }

        let look_scroll = look.clone();
        let page_rim = look.glass_rim(0.12);
        let page = container(
            scrollable(
                container(container(content).max_width(880.0).width(Length::Fill))
                    .width(Length::Fill)
                    .center_x(Length::Fill)
                    .padding([28, 44]),
            )
            .id(scrollable::Id::new("ratatoskr-page"))
            .height(Length::Fill)
            .style(move |_, s| look_scroll.scrollable_style(s)),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(page_bg)),
            text_color: Some(page_fg),
            border: Border {
                color: page_rim,
                width: 1.0,
                radius: Radius::from(12.0),
            },
            ..Default::default()
        });

        let status = row![
            text(if self.loading { "●" } else { "✓" })
                .size(look.sz(12.0))
                .color(if self.loading {
                    look.warning
                } else {
                    look.success
                }),
            text(&self.status).size(look.sz(11.5)).color(muted),
            Space::new(Length::Fill, 1),
            text(if self.dark_page {
                "Ratatoskr · Vefr · Dark"
            } else {
                "Ratatoskr · Vefr · Paper"
            })
            .size(look.sz(11.5))
            .color(muted),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .padding(Padding { top: 4.0, right: 14.0, bottom: 2.0, left: 6.0 });

        let look_frame = look.clone();
        let body = container(
            column![header, toolbar, page, status]
                .spacing(8)
                .height(Length::Fill),
        )
        .padding([10, 12])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| look_frame.window_frame(16.0));

        let grip = container(
            mouse_area(
                container(icon(Icon::ResizeGrip, 14.0, with_alpha(look.dim, 0.55))).padding(4),
            )
            .on_press(Message::WindowStartResize)
            .interaction(mouse::Interaction::ResizingDiagonallyDown),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End);

        stack![body, grip].into()
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn style(&self, _theme: &iced::Theme) -> iced::daemon::Appearance {
        iced::daemon::Appearance {
            background_color: Color::TRANSPARENT,
            text_color: self.look.text,
        }
    }

    fn form_view<'a>(&'a self, form: &'a FormSpec) -> Element<'a, Message> {
        let look = &self.look;
        let mut fields = column![].spacing(10).width(Length::Fill);
        for (index, field) in form.fields.iter().enumerate() {
            if field.kind == FieldKind::Hidden {
                continue;
            }
            if field.kind == FieldKind::Checkbox {
                fields = fields.push(
                    checkbox(&field.label, self.form_checks.contains(&(form.id, index)))
                        .on_toggle(move |checked| Message::FormCheck(form.id, index, checked)),
                );
                continue;
            }
            let value = self
                .form_values
                .get(&(form.id, index))
                .map_or(field.value.as_str(), String::as_str);
            let look_field = look.clone();
            let entry = text_input(&field.label, value)
                .secure(field.kind == FieldKind::Password)
                .on_input(move |value| Message::FormValue(form.id, index, value))
                .on_submit(Message::FormSubmit(form.id))
                .padding([9, 12])
                .size(look.sz(13.5))
                .width(Length::Fixed(430.0))
                .style(move |_, s| look_field.input_style(s));
            fields = fields
                .push(
                    text(if field.required {
                        format!("{} *", field.label)
                    } else {
                        field.label.clone()
                    })
                    .size(look.sz(13.0)),
                )
                .push(entry);
        }
        let look_submit = look.clone();
        fields = fields.push(
            button(text(form.submit_label.as_str()).size(look.sz(13.0)))
                .on_press(Message::FormSubmit(form.id))
                .padding([9, 18])
                .style(move |_, s| look_submit.primary_button(s)),
        );
        let look_card = look.clone();
        let dark_page = self.dark_page;
        container(fields)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| {
                if dark_page {
                    look_card.glass_card(12.0, 0.78)
                } else {
                    container::Style {
                        background: Some(Background::Color(Color::from_rgb8(229, 233, 240))),
                        border: Border {
                            color: Color::from_rgb8(216, 222, 233),
                            width: 1.0,
                            radius: Radius::from(12.0),
                        },
                        ..Default::default()
                    }
                }
            })
            .into()
    }
}

fn nav_button<'a>(
    look: &'a Look,
    kind: Icon,
    enabled: bool,
    message: Message,
) -> iced::widget::Button<'a, Message> {
    let l = look.clone();
    let tint = if enabled {
        look.text
    } else {
        with_alpha(look.dim, 0.45)
    };
    let button = button(icon(kind, 15.0, tint))
        .padding([8, 10])
        .style(move |_, s| l.glass_button(false, s));
    if enabled {
        button.on_press(message)
    } else {
        button
    }
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn origin(url: &str) -> Option<&str> {
    let scheme = url.find("://")? + 3;
    let end = url[scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |n| scheme + n);
    Some(&url[..end])
}

fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(*byte as char)
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn append_query(url: &str, body: &str) -> String {
    if body.is_empty() {
        return url.to_string();
    }
    let (before_fragment, fragment) = url
        .split_once('#')
        .map_or((url, ""), |(head, tail)| (head, tail));
    let separator = if before_fragment.contains('?') {
        '&'
    } else {
        '?'
    };
    if fragment.is_empty() {
        format!("{before_fragment}{separator}{body}")
    } else {
        format!("{before_fragment}{separator}{body}#{fragment}")
    }
}

fn main() -> iced::Result {
    iced::application(
        "Ratatoskr — ValkyrieOS Browser",
        Browser::update,
        Browser::view,
    )
    .theme(Browser::theme)
    .style(Browser::style)
    .subscription(Browser::subscription)
    .default_font(Font::with_name("Inter"))
    .window(window::Settings {
        size: Size::new(1100.0, 760.0),
        min_size: Some(Size::new(640.0, 480.0)),
        decorations: false,
        transparent: true,
        platform_specific: window::settings::PlatformSpecific {
            application_id: APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run_with(Browser::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn startup_uses_local_welcome_page() {
        let (browser, _) = Browser::new();
        assert_eq!(browser.address, HOME);
        assert_eq!(browser.document.title, "Welcome to Ratatoskr");
        assert!(!browser.loading);
    }

    #[test]
    fn fetches_and_parses_a_local_page() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            let body = "<title>Local test</title><h1>It works</h1>";
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let page = fetch::page(
            &PageRequest {
                url: format!("http://{address}/sample"),
                method: Method::Get,
            },
            None,
        )
        .unwrap();
        let document = engine::parse(&page.html, &page.final_url);
        server.join().unwrap();
        assert_eq!(document.title, "Local test");
        assert_eq!(document.blocks[0].runs[0].text, "It works");
        assert_eq!(page.final_url, format!("http://{address}/sample"));
    }

    #[test]
    fn password_forms_require_same_site_https_post() {
        let (mut browser, _) = Browser::new();
        browser.address = "http://example.org/login".into();
        browser.document = engine::parse(
            "<form method='post' action='/login'><input type='password' name='pass'></form>",
            &browser.address,
        );
        let _ = browser.submit_form(0);
        assert!(browser.status.contains("same-site HTTPS POST"));
        browser.address = "https://example.org/login".into();
        browser.document = engine::parse("<form method='post' action='https://other.example/login'><input type='password' name='pass'></form>", &browser.address);
        let _ = browser.submit_form(0);
        assert!(browser.status.contains("same-site HTTPS POST"));
        assert_eq!(
            append_query("https://example.org/find?q=one#results", "q=two"),
            "https://example.org/find?q=one&q=two#results"
        );
        assert_eq!(form_encode("a b&ü"), "a+b%26%C3%BC");
    }
}
