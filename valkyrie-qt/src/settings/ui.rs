//! What Settings pages are made of, and the machinery behind them. Everything here runs on the
//! interface thread; slow work goes to other threads through `later` and `background`.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use cxx_qt::CxxQtThread;
use serde::Serialize;
use serde_json::{json, Value};
use valkyrie_core::i18n::tr;

use super::qobject::SettingsModel;

/// One thing on a page.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Item {
    Section { text: String },
    Note { text: String },
    /// A name on the left, its controls on the right.
    Row { title: String, controls: Vec<Control> },
    /// Buttons side by side, wrapping onto more lines when they do not fit.
    Line { buttons: Vec<Control> },
    /// A bar that shows how full something is, 0 to 1.
    Level { value: f64 },
    /// Something only one page has, drawn by its own QML: `name` says which.
    Special { name: &'static str, data: Value, action: usize },
}

/// A control in a row.
#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Control {
    Toggle { on: bool, action: usize, enabled: bool, label: String },
    Choice { names: Vec<String>, selected: usize, action: usize, search: bool, enabled: bool },
    Slider { from: f64, to: f64, value: f64, action: usize, enabled: bool },
    Button { text: String, action: usize, enabled: bool, style: &'static str },
    /// Text to read; `select` lets it be selected and copied.
    Value { text: String, select: bool },
    /// A text field and a button; `pattern` (a JavaScript regular expression) says when the
    /// button may be pressed. The action gets the text.
    Entry { placeholder: String, button: String, pattern: String, action: usize },
    /// A clock that ticks by itself: the time `offset` seconds east of UTC.
    Clock { offset: i64, h24: bool },
}

impl Control {
    /// The same control, greyed out unless `on`.
    pub fn enabled(mut self, on: bool) -> Self {
        match &mut self {
            Control::Toggle { enabled, .. }
            | Control::Choice { enabled, .. }
            | Control::Slider { enabled, .. }
            | Control::Button { enabled, .. } => *enabled = on,
            _ => {}
        }
        self
    }

    /// A button drawn as the main action ("primary") or a risky one ("danger").
    pub fn style(mut self, kind: &'static str) -> Self {
        if let Control::Button { style, .. } = &mut self {
            *style = kind;
        }
        self
    }
}

/// A page as it is being drawn.
#[derive(Default)]
pub struct Ui {
    pub items: Vec<Item>,
}

impl Ui {
    pub fn section(&mut self, text: &str) {
        self.items.push(Item::Section { text: tr(text) });
    }

    pub fn note(&mut self, text: &str) {
        self.items.push(Item::Note { text: tr(text) });
    }

    pub fn row(&mut self, title: &str, control: Control) {
        self.row_with(title, vec![control]);
    }

    pub fn row_with(&mut self, title: &str, controls: Vec<Control>) {
        self.items.push(Item::Row { title: tr(title), controls });
    }

    pub fn line(&mut self, buttons: Vec<Control>) {
        self.items.push(Item::Line { buttons });
    }

    pub fn level(&mut self, value: f64) {
        self.items.push(Item::Level { value });
    }

    pub fn special(&mut self, name: &'static str, data: Value, action: impl Fn(&Value) + 'static) {
        let action = register(action);
        self.items.push(Item::Special { name, data, action });
    }
}

// ---- Controls

type Action = Rc<dyn Fn(&Value)>;

thread_local! {
    /// The handlers of the controls on show, by number.
    static ACTIONS: RefCell<Vec<Action>> = RefCell::default();
    /// The number of the first action in `ACTIONS`. Each drawing numbers on from the last, so
    /// a control that was drawn before (and acts late, as it goes) cannot reach a new one.
    static FIRST: Cell<usize> = const { Cell::new(0) };
}

pub fn register(action: impl Fn(&Value) + 'static) -> usize {
    ACTIONS.with(|a| {
        let mut all = a.borrow_mut();
        all.push(Rc::new(action));
        FIRST.with(Cell::get) + all.len() - 1
    })
}

pub fn run_action(number: i32, value: &Value) {
    let Some(index) = usize::try_from(number).ok().and_then(|n| n.checked_sub(FIRST.with(Cell::get))) else { return };
    let action = ACTIONS.with(|a| a.borrow().get(index).cloned());
    if let Some(action) = action {
        action(value);
    }
}

pub fn toggle(on: bool, changed: impl Fn(bool) + 'static) -> Control {
    let action = register(move |v| changed(v.as_bool().unwrap_or(false)));
    Control::Toggle { on, action, enabled: true, label: String::new() }
}

/// A switch whose purpose a screen reader should name ("Mute", for a row of several controls).
pub fn labelled_toggle(label: &str, on: bool, changed: impl Fn(bool) + 'static) -> Control {
    match toggle(on, changed) {
        Control::Toggle { on, action, enabled, .. } => Control::Toggle { on, action, enabled, label: tr(label) },
        other => other,
    }
}

/// A drop-down list. `chosen` runs when the person picks another entry.
pub fn choice<S: AsRef<str>>(names: &[S], selected: usize, chosen: impl Fn(usize) + 'static) -> Control {
    let names: Vec<String> = names.iter().map(|n| n.as_ref().to_string()).collect();
    let count = names.len();
    let action = register(move |v| {
        if let Some(i) = v.as_u64().and_then(|n| usize::try_from(n).ok()) {
            if i < count {
                chosen(i);
            }
        }
    });
    Control::Choice { names, selected, action, search: false, enabled: true }
}

/// A drop-down with a search box, for long lists.
pub fn searchable<S: AsRef<str>>(names: &[S], selected: usize, chosen: impl Fn(usize) + 'static) -> Control {
    match choice(names, selected, chosen) {
        Control::Choice { names, selected, action, enabled, .. } => Control::Choice { names, selected, action, search: true, enabled },
        other => other,
    }
}

/// One of a fixed set of values, each with its (translated) name.
pub fn pick<T: Copy + PartialEq + 'static>(options: &'static [(&'static str, T)], current: T, chosen: impl Fn(T) + 'static) -> Control {
    let names: Vec<String> = options.iter().map(|o| tr(o.0)).collect();
    let selected = options.iter().position(|o| o.1 == current).unwrap_or(0);
    choice(&names, selected, move |i| {
        if let Some(option) = options.get(i) {
            chosen(option.1);
        }
    })
}

/// Runs slider changes off the Qt UI thread, coalescing rapid intermediate ticks while an update
/// is running and exiting its worker thread cleanly as soon as the queue drains.
struct CoalescedSlider<F> {
    state: Mutex<(Option<i32>, bool)>,
    apply: F,
}

impl<F: Fn(i32) + Send + Sync + 'static> CoalescedSlider<F> {
    fn new(apply: F) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new((None, false)),
            apply,
        })
    }

    fn send(self: &Arc<Self>, val: i32) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.0 = Some(val);
        if !guard.1 {
            guard.1 = true;
            let worker = Arc::clone(self);
            std::thread::spawn(move || loop {
                let next = {
                    let mut g = worker.state.lock().unwrap_or_else(|e| e.into_inner());
                    match g.0.take() {
                        Some(v) => v,
                        None => {
                            g.1 = false;
                            return;
                        }
                    }
                };
                (worker.apply)(next);
            });
        }
    }
}

/// A slider in whole steps. `changed` runs off the interface thread via a coalescing worker so
/// file writes, theme exports, socket calls and subprocesses never stall pointer events.
pub fn scale(from: f64, to: f64, current: f64, changed: impl Fn(i32) + Send + Sync + 'static) -> Control {
    let worker = CoalescedSlider::new(changed);
    let action = register(move |v| worker.send(v.as_f64().unwrap_or(0.0).round() as i32));
    Control::Slider { from, to, value: current.clamp(from, to), action, enabled: true }
}

pub fn button(text: &str, pressed: impl Fn() + 'static) -> Control {
    let action = register(move |_| pressed());
    Control::Button { text: tr(text), action, enabled: true, style: "" }
}

pub fn value(text: &str) -> Control {
    Control::Value { text: text.to_string(), select: false }
}

/// Text that can be selected and copied (addresses, numbers).
pub fn copyable(text: &str) -> Control {
    Control::Value { text: text.to_string(), select: true }
}

pub fn entry(placeholder: &str, button: &str, pattern: &str, done: impl Fn(String) + 'static) -> Control {
    let action = register(move |v| done(v.as_str().unwrap_or_default().to_string()));
    Control::Entry { placeholder: placeholder.to_string(), button: tr(button), pattern: pattern.to_string(), action }
}

// ---- The page on show, redrawing it, and work done off the interface thread

#[derive(Default)]
struct State {
    page: String,
    /// Goes up each time a page is opened afresh, so that late answers for an old visit are dropped.
    visit: u64,
    new_page: Option<String>,
    redraw: bool,
    /// Answers of slow work, by name, for this visit.
    cache: HashMap<String, Box<dyn Any>>,
    running: HashSet<String>,
    pinned: Option<Value>,
    pinned_changed: bool,
    dialog: Option<(Value, Rc<dyn Fn(bool, Answer)>)>,
    dialog_changed: bool,
    ticks: Vec<Tick>,
    waiting: HashMap<u64, Box<dyn FnOnce(Box<dyn Any + Send>)>>,
    next_job: u64,
}

struct Tick {
    every: Duration,
    last: Instant,
    run: Rc<dyn Fn()>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static DRAWING: Cell<bool> = const { Cell::new(false) };
}

/// How other threads reach the window.
struct Thread(CxxQtThread<SettingsModel>);
// SAFETY: CxxQtThread is made to be sent to other threads; it only queues work for the Qt thread.
unsafe impl Sync for Thread {}
static THREAD: OnceLock<Thread> = OnceLock::new();

pub fn set_thread(thread: CxxQtThread<SettingsModel>) {
    let _ = THREAD.set(Thread(thread));
}

/// Run `work` on the interface thread, from any thread.
fn on_interface(work: impl FnOnce() + Send + 'static) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.0.queue(move |model| {
            work();
            super::apply(model);
        });
    }
}

pub fn showing() -> String {
    STATE.with(|s| s.borrow().page.clone())
}

/// Go to a page, at its top, with nothing kept from an earlier visit.
pub fn open_page(id: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        // Keys pressed elsewhere must not be held back for a shortcut nobody is choosing.
        if s.page == "shortcuts" && id != "shortcuts" {
            valkyrie_core::shortcuts::capture(false);
        }
        s.page = id.to_string();
        s.visit += 1;
        s.cache.clear();
        s.running.clear();
        s.new_page = Some(id.to_string());
    });
}

/// Draw the page again soon (after the handler that asked has finished).
pub fn refresh() {
    STATE.with(|s| s.borrow_mut().redraw = true);
}

/// Draw `id` again if it is still the page on show.
pub fn refresh_page(id: &str) {
    if showing() == id {
        refresh();
    }
}

pub fn take_new_page() -> Option<String> {
    STATE.with(|s| s.borrow_mut().new_page.take())
}

pub fn take_redraw() -> bool {
    STATE.with(|s| std::mem::take(&mut s.borrow_mut().redraw))
}

/// Called before a page is drawn: its controls, timers and pinned line start again.
pub fn start_drawing() {
    ACTIONS.with(|a| {
        let mut all = a.borrow_mut();
        // Numbers stay below i32::MAX, which is what QML sends back.
        FIRST.with(|f| f.set((f.get() + all.len()) % 1_000_000_000));
        all.clear();
    });
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.ticks.clear();
        s.pinned = None;
        s.redraw = false;
    });
    DRAWING.with(|d| d.set(true));
}

/// The answer of slow `work` named `key`, once it has come: `None` (and the work started) until
/// then. The page is drawn again when it arrives.
pub fn later<T: Clone + Send + 'static>(key: &str, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (found, visit, start) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let found = s.cache.get(key).and_then(|v| v.downcast_ref::<T>()).cloned();
        let start = found.is_none() && s.running.insert(key.to_string());
        (found, s.visit, start)
    });
    if start {
        let key = key.to_string();
        std::thread::spawn(move || {
            let answer = work();
            on_interface(move || {
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    if s.visit == visit {
                        s.running.remove(&key);
                        s.cache.insert(key, Box::new(answer));
                        s.redraw = true;
                    }
                });
            });
        });
    }
    found
}

/// Forget the answer named `key`, so that the next drawing asks again.
pub fn forget(key: &str) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.cache.remove(key);
        s.running.remove(key);
    });
}

/// Do `work` on another thread, then `then` with its answer on the interface thread.
pub fn background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(T) + 'static) {
    let job = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.next_job += 1;
        let job = s.next_job;
        let then: Box<dyn FnOnce(Box<dyn Any + Send>)> = Box::new(move |answer| {
            if let Ok(answer) = answer.downcast::<T>() {
                then(*answer);
            }
        });
        s.waiting.insert(job, then);
        job
    });
    std::thread::spawn(move || {
        let answer: Box<dyn Any + Send> = Box::new(work());
        on_interface(move || {
            let then = STATE.with(|s| s.borrow_mut().waiting.remove(&job));
            if let Some(then) = then {
                then(answer);
            }
        });
    });
}

/// Run something that needs administrator rights, then `done` with whether it worked.
pub fn as_admin(title: &'static str, program: &str, args: &[&str], done: impl FnOnce(bool) + 'static) {
    let words: Vec<String> = std::iter::once(program).chain(args.iter().copied()).map(String::from).collect();
    background(
        move || {
            let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
            valkyrie_core::run::as_admin(&tr(title), &words[0], &args)
        },
        done,
    );
}

/// A script in a terminal, then `done` with whether it worked. Values go in `args`.
pub fn in_terminal(title: &str, script: &str, args: &[&str], done: impl FnOnce(bool) + 'static) {
    let (title, script) = (tr(title), script.to_string());
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    background(
        move || {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            valkyrie_core::run::in_terminal(&title, &script, &args)
        },
        done,
    );
}

pub fn notify(title: &str, text: &str) {
    valkyrie_core::run::notify(&tr(title), &tr(text));
}

/// Run `work` every so often while this page is on show (from the next tick on).
pub fn every(interval: Duration, work: impl Fn() + 'static) {
    STATE.with(|s| s.borrow_mut().ticks.push(Tick { every: interval, last: Instant::now(), run: Rc::new(work) }));
}

pub fn run_ticks() {
    let due: Vec<Rc<dyn Fn()>> = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let now = Instant::now();
        s.ticks
            .iter_mut()
            .filter(|t| now.duration_since(t.last) >= t.every)
            .map(|t| {
                t.last = now;
                t.run.clone()
            })
            .collect()
    });
    for work in due {
        work();
    }
}

// ---- What stays above the page, and questions

/// Show `text` above the page with `buttons` (`None` hides it).
pub fn set_pinned(pinned: Option<(String, Vec<Control>)>) {
    let value = pinned.map(|(text, buttons)| json!({ "text": text, "buttons": buttons }));
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.pinned != value {
            s.pinned = value;
            s.pinned_changed = true;
        }
    });
}

pub fn pinned_json() -> String {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.pinned_changed = false;
        s.pinned.as_ref().map_or_else(|| "null".into(), Value::to_string)
    })
}

pub fn take_pinned_change() -> Option<String> {
    let changed = STATE.with(|s| s.borrow().pinned_changed);
    changed.then(pinned_json)
}

/// A question over the window.
#[derive(Default, Clone)]
pub struct Question {
    pub title: String,
    pub text: String,
    pub accept: String,
    pub danger: bool,
    /// A text field, with this placeholder ("" for none).
    pub field: String,
    pub password: bool,
    /// Why the last answer was not taken.
    pub error: String,
    /// A second field above the first, with this placeholder ("" for none).
    pub name: String,
    /// Working on the answer: everything is greyed out until the next question or `close_dialog`.
    pub busy: bool,
}

/// What was typed into a question's fields.
#[derive(Default, Clone)]
pub struct Answer {
    pub text: String,
    pub name: String,
}

/// Ask, then `answered` with whether the person went ahead and what they typed. The question
/// goes away when answered, unless `answered` asks again.
pub fn ask(question: Question, answered: impl Fn(bool, Answer) + 'static) {
    let value = json!({
        "title": tr(&question.title),
        "text": tr(&question.text),
        "accept": tr(&question.accept),
        "danger": question.danger,
        "field": tr(&question.field),
        "password": question.password,
        "error": question.error,
        "name": tr(&question.name),
        "busy": question.busy,
    });
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dialog = Some((value, Rc::new(answered)));
        s.dialog_changed = true;
    });
}

/// A yes-or-no question: `yes` runs when the person agrees.
pub fn confirm(title: &str, text: &str, accept: &str, yes: impl Fn() + 'static) {
    let question = Question { title: title.into(), text: text.into(), accept: accept.into(), ..Question::default() };
    ask(question, move |ok, _| {
        if ok {
            yes();
        }
    });
}

/// Take the question away.
pub fn close_dialog() {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dialog = None;
        s.dialog_changed = true;
    });
}

/// `text` is JSON: {text, name}.
pub fn answer(ok: bool, text: &str) {
    let typed: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let field = |key: &str| typed.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let typed = Answer { text: field("text"), name: field("name") };
    let answered = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.dialog_changed = true;
        s.dialog.take().map(|d| d.1)
    });
    if let Some(answered) = answered {
        answered(ok, typed);
    }
}

pub fn take_dialog_change() -> Option<String> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !std::mem::take(&mut s.dialog_changed) {
            return None;
        }
        Some(s.dialog.as_ref().map_or_else(|| "null".into(), |d| d.0.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Condvar;

    #[test]
    fn coalesced_slider_applies_latest_in_order_and_exits_worker() {
        let (tx, rx) = std::sync::mpsc::channel();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let gate_worker = Arc::clone(&gate);
        let slider = CoalescedSlider::new(move |v| {
            if v == 10 {
                let mut ready = gate_worker.0.lock().unwrap();
                while !*ready {
                    ready = gate_worker.1.wait(ready).unwrap();
                }
            }
            let _ = tx.send(v);
        });
        slider.send(10);
        std::thread::sleep(Duration::from_millis(15));
        for v in 11..=85 {
            slider.send(v);
        }
        {
            let mut ready = gate.0.lock().unwrap();
            *ready = true;
            gate.1.notify_all();
        }
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 10);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 85);
        assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
        // Worker thread exits once drained.
        std::thread::sleep(Duration::from_millis(20));
        assert!(!slider.state.lock().unwrap().1);
    }
}
