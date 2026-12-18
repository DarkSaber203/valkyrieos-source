//! Ratatoskr: the ValkyrieOS browser powered by the original Vefr engine.
mod fetch;

use std::collections::{HashMap, HashSet};

use iced::{
    font, keyboard,
    widget::{
        button, checkbox, column, container, image as iced_image, rich_text, row, scrollable, span,
        text, text_input, Space,
    },
    window, Alignment, Background, Color, Element, Font, Length, Padding, Size, Subscription, Task,
};
use valkyrie_theme::Look;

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
    Key(keyboard::Key, keyboard::Modifiers),
}

#[derive(Debug, Clone)]
struct LoadedPage {
    final_url: String,
    document: Document,
}

struct Browser {
    look: Look,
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
            Message::Key(key, mods) => {
                if mods.control() {
                    match key.as_ref() {
                        keyboard::Key::Character("r") => return self.update(Message::Reload),
                        keyboard::Key::Character("l") => {
                            return text_input::focus("ratatoskr-address")
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        keyboard::on_key_press(|key, mods| Some(Message::Key(key, mods)))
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
        let muted = self.look.dim;
        let toolbar = row![
            nav_button("←", self.cursor > 0, Message::Back),
            nav_button("→", self.cursor + 1 < self.history.len(), Message::Forward),
            nav_button("↻", true, Message::Reload),
            nav_button("⌂", true, Message::Home),
            text_input("Enter a web address", &self.address)
                .id("ratatoskr-address")
                .on_input(Message::Address)
                .on_submit(Message::Go)
                .padding(11)
                .size(16)
                .width(Length::Fill),
            button("Go").on_press(Message::Go).padding([10, 18]),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([12, 16]);

        let mut content = column![].spacing(10).width(Length::Fill);
        if self.document.blocks.is_empty() && self.loading {
            content = content.push(text("Opening page…").size(20).color(muted));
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
                            button(shown).on_press(Message::Link(url.clone())).into()
                        } else {
                            shown.into()
                        }
                    }
                    Some(Err(problem)) => text(format!("[{} — {}]", spec.alt, problem))
                        .color(muted)
                        .into(),
                    None => text(format!("[Loading image: {}]", spec.alt))
                        .color(muted)
                        .into(),
                };
                content = content.push(image_view);
                continue;
            }
            if let BlockKind::Form(form) = &block.kind {
                content = content.push(self.form_view(form));
                continue;
            }
            let size = match &block.kind {
                BlockKind::Heading(1) => 32,
                BlockKind::Heading(2) => 27,
                BlockKind::Heading(3) => 23,
                BlockKind::Heading(_) => 20,
                _ => 16,
            };
            let mut spans = Vec::with_capacity(block.runs.len());
            for run in &block.runs {
                let mut piece = span(run.text.clone());
                if let Some(url) = &run.href {
                    piece = piece
                        .link(url.clone())
                        .underline(true)
                        .color(Color::from_rgb8(32, 93, 166));
                } else if let Some([r, g, b]) = run.color {
                    piece = piece.color(Color::from_rgb8(r, g, b));
                }
                if run.bold || matches!(&block.kind, BlockKind::Heading(_)) {
                    piece = piece.font(Font {
                        weight: font::Weight::Bold,
                        ..Font::default()
                    });
                }
                if run.italic || block.kind == BlockKind::Quote {
                    piece = piece.font(Font {
                        style: font::Style::Italic,
                        ..Font::default()
                    });
                }
                spans.push(piece);
            }
            let element: Element<'_, String> =
                rich_text(spans).size(size).width(Length::Fill).into();
            let element = element.map(Message::Link);
            let block_view = container(element).width(Length::Fill).padding(
                if matches!(&block.kind, BlockKind::Heading(_)) {
                    Padding::new(8.0)
                } else {
                    Padding::new(3.0)
                },
            );
            content = content.push(block_view);
        }
        let page = container(
            scrollable(container(content).padding([32, 56]).width(Length::Fill))
                .id(scrollable::Id::new("ratatoskr-page"))
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::WHITE)),
            text_color: Some(Color::from_rgb8(28, 32, 39)),
            ..Default::default()
        });
        let status = row![
            text(if self.loading { "●" } else { "✓" }).color(if self.loading {
                self.look.warning
            } else {
                self.look.success
            }),
            text(&self.status).size(12).color(muted),
            Space::new(Length::Fill, 1),
            text("Ratatoskr · Vefr engine").size(12).color(muted),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .padding([6, 16]);
        container(column![toolbar, page, status].height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(self.look.bg)),
                ..Default::default()
            })
            .into()
    }

    fn theme(&self) -> iced::Theme {
        self.look.iced_theme()
    }

    fn form_view<'a>(&'a self, form: &'a FormSpec) -> Element<'a, Message> {
        let mut fields = column![].spacing(8).width(Length::Fill);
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
            let entry = text_input(&field.label, value)
                .secure(field.kind == FieldKind::Password)
                .on_input(move |value| Message::FormValue(form.id, index, value))
                .on_submit(Message::FormSubmit(form.id))
                .padding(10)
                .width(Length::Fixed(430.0));
            fields = fields
                .push(
                    text(if field.required {
                        format!("{} *", field.label)
                    } else {
                        field.label.clone()
                    })
                    .size(14),
                )
                .push(entry);
        }
        fields = fields.push(
            button(form.submit_label.as_str())
                .on_press(Message::FormSubmit(form.id))
                .padding([10, 18]),
        );
        container(fields)
            .padding(16)
            .width(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb8(244, 247, 250))),
                ..Default::default()
            })
            .into()
    }
}

fn nav_button(
    label: &'static str,
    enabled: bool,
    message: Message,
) -> iced::widget::Button<'static, Message> {
    let button = button(label).padding([9, 14]);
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
    .subscription(Browser::subscription)
    .window(window::Settings {
        size: Size::new(1100.0, 760.0),
        min_size: Some(Size::new(640.0, 480.0)),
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
