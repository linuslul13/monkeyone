//! The iced UI: a compact, Apple-style control panel opened from the tray.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iced::widget::{
    button, center, column, container, horizontal_space, mouse_area, opaque, row, scrollable,
    stack, svg, text, text_input, toggler, Space,
};
use iced::{keyboard, window, Alignment, Color, Element, Length, Size, Subscription, Task, Theme};

use crate::trf;
use crate::lang::tr;
use crate::bridge;
use crate::diagnosis::Step;
use crate::icons::Icon;
use crate::model::*;
use crate::theme::{self as th, size, Palette};

const WIDTH: f32 = 392.0;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const WEBSITE: &str = env!("CARGO_PKG_HOMEPAGE");
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const NEW_ISSUE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new/choose");
const LICENSE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE");

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// --- state ---------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Sheet {
    Credentials {
        req: CredentialRequest,
        values: Vec<String>,
        remember: bool,
    },
    Import {
        path: PathBuf,
        name: String,
    },
    Details(String),
    ConfirmRemove {
        path: String,
        name: String,
    },
    Alert {
        title: String,
        message: String,
    },
    About,
}

pub struct App {
    window: Option<window::Id>,
    snap: Arc<Snapshot>,
    palette: Palette,
    query: String,
    sheets: Vec<Sheet>,
    pending: HashMap<String, Instant>,
    started: Instant,
    pulse: f32,
    /// When the snowflakes (or hearts, stars …) started to fall.
    party: Option<Instant>,
    /// They fall by themselves once a day.
    celebrated: Option<chrono::NaiveDate>,
    /// The first snapshot, and with it the settings, has arrived.
    loaded: bool,
    now: u64,
    log: VecDeque<LogEntry>,
    /// `Some(filter)` while the log page is shown; filter = source name.
    log_view: Option<Option<String>>,
    /// Show every message, or only the important ones.
    log_details: bool,
    /// Keep the newest line in view.
    log_follow: bool,
    log_offset: f32,
}

#[derive(Debug, Clone)]
pub enum Message {
    Ui(UiEvent),
    WindowClosed(window::Id),
    Escape,
    /// Tab / Shift+Tab: move keyboard focus within the active dialog.
    FocusMove { back: bool },
    FocusFrom { current: Option<iced::advanced::widget::Id>, back: bool },
    Frame(Instant),
    Celebrate,
    Tick,
    Query(String),
    Toggle(String, bool),
    Backend(Command),
    OpenDetails(String),
    Dismiss,
    CredInput(usize, String),
    CredRemember(bool),
    CredFocusNext(usize),
    CredSubmit,
    CredCancel,
    ImportName(String),
    ImportSubmit,
    AskRemove(String),
    RemoveConfirmed(String),
    SetStartup(String),
    About,
    Quit,
    OpenLog(Option<String>),
    CloseLog,
    CopyLog,
    ClearLog,
    LogDetails(bool),
    LogScrolled(scrollable::Viewport),
    Noop,
}

pub fn run(start_hidden: bool) -> iced::Result {
    iced::daemon(App::title, App::update, App::view)
        .subscription(App::subscription)
        .theme(App::theme)
        .font(include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-Medium.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-Bold.ttf").as_slice())
        .default_font(th::FONT)
        .antialiasing(true)
        .run_with(move || App::new(start_hidden))
}

impl App {
    fn new(start_hidden: bool) -> (Self, Task<Message>) {
        let mut app = App {
            window: None,
            snap: Arc::new(Snapshot::default()),
            palette: Palette::new(!cfg!(debug_assertions) || std::env::var_os("MONKEY_LIGHT").is_none()),
            query: String::new(),
            sheets: vec![],
            pending: HashMap::new(),
            started: Instant::now(),
            pulse: 0.0,
            party: None,
            celebrated: None,
            loaded: false,
            now: now(),
            log: VecDeque::new(),
            log_view: None,
            log_details: true,
            log_follow: true,
            log_offset: 0.0,
        };
        #[cfg(debug_assertions)]
        demo::sheets(&mut app.sheets);
        #[cfg(debug_assertions)]
        demo::log(&mut app);
        let task = if start_hidden { Task::none() } else { app.open_window() };
        (app, task)
    }

    fn title(&self, _id: window::Id) -> String {
        APP_NAME.into()
    }

    fn theme(&self, _id: window::Id) -> Theme {
        self.palette.iced_theme()
    }

    fn open_window(&mut self) -> Task<Message> {
        if let Some(id) = self.window {
            return window::gain_focus(id);
        }
        let (id, task) = window::open(window::Settings {
            size: Size::new(WIDTH, 680.0),
            min_size: Some(Size::new(340.0, 420.0)),
            position: window::Position::Centered,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.into(),
                ..Default::default()
            },
            ..Default::default()
        });
        self.window = Some(id);
        self.celebrate();
        task.map(|_| Message::Noop)
    }

    /// Lets it snow once a day while there is something to celebrate.
    fn celebrate(&mut self) {
        let today = today();
        if self.window.is_some() && self.loaded && self.snap.app.effects && self.celebrated != Some(today) && crate::season::greeting(today).is_some() {
            self.celebrated = Some(today);
            self.party = Some(Instant::now());
        }
    }

    /// Text inputs reachable with Tab, in order, for whatever is on top.
    fn focus_ring(&self) -> Vec<text_input::Id> {
        match self.sheets.last() {
            Some(Sheet::Credentials { req, .. }) => {
                (0..req.fields.len()).map(|i| text_input::Id::new(format!("cred-{i}"))).collect()
            }
            Some(Sheet::Import { .. }) => vec![text_input::Id::new("import-name")],
            Some(_) => vec![],
            None if self.log_view.is_some() => vec![],
            None => vec![text_input::Id::new("search")],
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(ui_events),
            window::close_events().map(Message::WindowClosed),
            keyboard::on_key_press(|key, mods| match key {
                keyboard::Key::Named(keyboard::key::Named::Escape) => Some(Message::Escape),
                keyboard::Key::Named(keyboard::key::Named::Tab) => Some(Message::FocusMove { back: mods.shift() }),
                _ => None,
            }),
        ];
        if self.window.is_some() {
            let animating = self
                .snap
                .sessions
                .iter()
                .any(|s| matches!(s.status.phase(), Phase::Busy | Phase::Auth))
                || !self.pending.is_empty();
            if self.party.is_some() {
                subs.push(iced::time::every(Duration::from_millis(25)).map(Message::Frame));
            } else if animating {
                subs.push(iced::time::every(Duration::from_millis(50)).map(Message::Frame));
            } else if !self.snap.sessions.is_empty() {
                subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick));
            }
        }
        Subscription::batch(subs)
    }

    // --- update ------------------------------------------------------------------

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Ui(ev) => return self.on_event(ev),
            Message::WindowClosed(id) => {
                if self.window == Some(id) {
                    self.window = None;
                }
            }
            Message::Escape => {
                if let Some(top) = self.sheets.last() {
                    if let Sheet::Credentials { .. } = top {
                        return self.update(Message::CredCancel);
                    }
                    self.sheets.pop();
                } else if self.log_view.is_some() {
                    self.log_view = None;
                } else if let Some(id) = self.window {
                    return window::close(id);
                }
            }
            Message::FocusMove { back } => {
                return iced::advanced::widget::operate(find_focused())
                    .map(move |current| Message::FocusFrom { current, back });
            }
            Message::FocusFrom { current, back } => {
                let ring = self.focus_ring();
                if ring.is_empty() {
                    return Task::none();
                }
                let pos = current.and_then(|c| ring.iter().position(|id| iced::advanced::widget::Id::from(id.clone()) == c));
                let next = match (pos, back) {
                    (Some(i), false) => (i + 1) % ring.len(),
                    (Some(i), true) => (i + ring.len() - 1) % ring.len(),
                    (None, false) => 0,
                    (None, true) => ring.len() - 1,
                };
                return text_input::focus(ring[next].clone());
            }
            Message::Frame(t) => {
                let s = (t - self.started).as_secs_f32();
                self.pulse = if self.snap.app.effects { (s * std::f32::consts::TAU / 1.4).sin() * 0.5 + 0.5 } else { 1.0 };
                if self.party.is_some_and(|start| !self.snap.app.effects || start.elapsed().as_secs_f32() > crate::confetti::DURATION) {
                    self.party = None;
                }
                self.now = now();
                self.pending.retain(|_, at| at.elapsed() < Duration::from_secs(6));
            }
            Message::Celebrate => self.party = self.snap.app.effects.then(Instant::now),
            Message::Tick => self.now = now(),
            Message::Query(q) => self.query = q,
            Message::Toggle(config, on) => {
                if on {
                    self.pending.insert(config.clone(), Instant::now());
                    bridge::send_command(Command::Connect(config));
                } else if let Some(s) = self.snap.session_for_config(&config) {
                    self.pending.remove(&config);
                    bridge::send_command(Command::Disconnect(s.path.clone()));
                }
            }
            Message::Backend(cmd) => bridge::send_command(cmd),
            Message::OpenDetails(path) => self.sheets.push(Sheet::Details(path)),
            Message::Dismiss => {
                self.sheets.pop();
            }
            Message::CredInput(i, v) => {
                if let Some(Sheet::Credentials { values, .. }) = self.sheets.last_mut() {
                    if let Some(slot) = values.get_mut(i) {
                        *slot = v;
                    }
                }
            }
            Message::CredRemember(r) => {
                if let Some(Sheet::Credentials { remember, .. }) = self.sheets.last_mut() {
                    *remember = r;
                }
            }
            Message::CredFocusNext(i) => {
                return text_input::focus(text_input::Id::new(format!("cred-{}", i + 1)));
            }
            Message::CredSubmit => {
                if let Some(Sheet::Credentials { req, values, remember }) = self.sheets.last().cloned() {
                    // OpenVPN takes no empty answers and would end the session.
                    if let Some(i) = values.iter().position(String::is_empty) {
                        return text_input::focus(text_input::Id::new(format!("cred-{i}")));
                    }
                    self.sheets.pop();
                    let values = req.fields.iter().map(|f| f.label.clone()).zip(values).collect();
                    bridge::send_command(Command::ProvideCredentials {
                        session_path: req.session_path,
                        values,
                        remember,
                    });
                }
            }
            Message::CredCancel => {
                if let Some(Sheet::Credentials { req, .. }) = self.sheets.last().cloned() {
                    self.sheets.pop();
                    bridge::send_command(Command::CancelCredentials(req.session_path));
                }
            }
            Message::ImportName(n) => {
                if let Some(Sheet::Import { name, .. }) = self.sheets.last_mut() {
                    *name = n;
                }
            }
            Message::ImportSubmit => {
                if let Some(Sheet::Import { path, name }) = self.sheets.last().cloned() {
                    if !name.trim().is_empty() {
                        self.sheets.pop();
                        bridge::send_command(Command::Import { name: name.trim().to_string(), path });
                    }
                }
            }
            Message::AskRemove(path) => {
                let name = self.config_name(&path);
                self.sheets.push(Sheet::ConfirmRemove { path, name });
            }
            Message::RemoveConfirmed(path) => {
                self.sheets.retain(|s| !matches!(s, Sheet::Details(p) | Sheet::ConfirmRemove { path: p, .. } if *p == path));
                bridge::send_command(Command::RemoveConfig(path));
            }
            Message::SetStartup(s) => bridge::send_command(Command::SetStartup(s)),
            Message::About => self.sheets.push(Sheet::About),
            Message::Quit => crate::quit(),
            Message::OpenLog(filter) => {
                self.log_view = Some(filter);
                self.log_follow = true;
                self.log_offset = 0.0;
                self.sheets.retain(|s| matches!(s, Sheet::Credentials { .. }));
                return scrollable::snap_to(log_id(), scrollable::RelativeOffset::END);
            }
            Message::CloseLog => self.log_view = None,
            Message::CopyLog => {
                let filter = self.log_view.clone().flatten();
                let text: String = self
                    .log
                    .iter()
                    .filter(|e| filter.as_ref().map_or(true, |f| &e.source == f) && self.log_shows(e))
                    .map(|e| format!("{} {:5} [{}] {}\n", fmt_clock(e.ts), e.level.tag(), e.source, e.text))
                    .collect();
                return iced::clipboard::write(text);
            }
            Message::ClearLog => self.log.clear(),
            Message::LogDetails(on) => {
                self.log_details = on;
                if self.log_follow {
                    return scrollable::snap_to(log_id(), scrollable::RelativeOffset::END);
                }
            }
            // New lines pull the view along until someone scrolls up to read.
            Message::LogScrolled(view) => {
                let y = view.absolute_offset().y;
                if view.content_bounds().height - view.bounds().height - y < 8.0 {
                    self.log_follow = true;
                } else if y < self.log_offset {
                    self.log_follow = false;
                }
                self.log_offset = y;
            }
            Message::Noop => {}
        }
        Task::none()
    }

    fn on_event(&mut self, ev: UiEvent) -> Task<Message> {
        match ev {
            UiEvent::Snapshot(s) => {
                #[cfg(debug_assertions)]
                let s = demo::snapshot(s);
                self.pending.retain(|cfg, _| s.session_for_config(cfg).is_none());
                // Close detail sheets of profiles that disappeared.
                self.sheets.retain(|sh| match sh {
                    Sheet::Details(p) => s.configs.iter().any(|c| &c.path == p),
                    _ => true,
                });
                self.snap = s;
                self.loaded = true;
                self.celebrate();
                self.now = now();
            }
            UiEvent::Credentials(req) => {
                self.sheets.retain(|s| !matches!(s, Sheet::Credentials { req: r, .. } if r.session_path == req.session_path));
                let values = req.fields.iter().map(|f| f.value.clone()).collect();
                let remember = req.remember;
                self.sheets.push(Sheet::Credentials { req, values, remember });
                let focus = text_input::focus(text_input::Id::new("cred-0"));
                return Task::batch([self.open_window(), focus]);
            }
            UiEvent::CredentialsClosed(path) => {
                self.sheets.retain(|s| !matches!(s, Sheet::Credentials { req, .. } if req.session_path == path));
            }
            UiEvent::ImportPicked(path) => {
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.sheets.push(Sheet::Import { path, name });
                return Task::batch([
                    self.open_window(),
                    text_input::focus(text_input::Id::new("import-name")),
                ]);
            }
            UiEvent::Alert { title, message } => self.sheets.push(Sheet::Alert { title, message }),
            UiEvent::Dark(d) => self.palette = Palette::new(d),
            UiEvent::Log(entry) => {
                self.log.push_back(entry);
                while self.log.len() > 5000 {
                    self.log.pop_front();
                }
                if self.log_view.is_some() && self.log_follow && self.window.is_some() {
                    return scrollable::snap_to(log_id(), scrollable::RelativeOffset::END);
                }
            }
            UiEvent::Show => return self.open_window(),
            UiEvent::Quit => crate::quit(),
        }
        Task::none()
    }

    fn log_shows(&self, e: &LogEntry) -> bool {
        self.log_details || e.level != LogLevel::Debug
    }

    fn config_name(&self, path: &str) -> String {
        self.snap
            .configs
            .iter()
            .find(|c| c.path == path)
            .map(|c| c.name.clone())
            .unwrap_or_default()
    }

    fn phase_color(&self, phase: Phase) -> Color {
        let p = &self.palette;
        match phase {
            Phase::Connected => p.green,
            Phase::Busy => p.orange,
            Phase::Auth => p.blue,
            Phase::Paused => p.gray,
            Phase::Error => p.red,
            Phase::Idle => p.gray,
        }
    }

    // --- view ----------------------------------------------------------------------

    fn view(&self, _id: window::Id) -> Element<'_, Message> {
        let p = self.palette;
        let content: Element<'_, Message> = match &self.log_view {
            Some(filter) => self.log_page(filter.as_deref()),
            None => column![self.header(), self.body()].into(),
        };
        let greeting = crate::season::greeting(today()).filter(|_| self.snap.app.effects);
        let content = column![].push_maybe(greeting.map(|(words, color)| greeting_bar(words, color))).push(content);
        let base = container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(th::window_bg(p));

        let falling = self.party.zip(crate::season::edition(today()).party());
        match self.sheets.last() {
            None => match falling {
                Some((start, party)) => stack![base, crate::confetti::confetti(party, start.elapsed().as_secs_f32())].into(),
                None => base.into(),
            },
            Some(sheet) => {
                let card = container(self.sheet(sheet))
                    .max_width(340)
                    .padding(22)
                    .style(th::sheet(p));
                let dismissable = !matches!(sheet, Sheet::Credentials { .. } | Sheet::Import { .. });
                let overlay = container(center(card).padding(20))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(th::scrim(p));
                let overlay: Element<'_, Message> = if dismissable {
                    mouse_area(overlay).on_press(Message::Dismiss).into()
                } else {
                    overlay.into()
                };
                stack![base, opaque(overlay)].into()
            }
        }
    }

    fn header(&self) -> Element<'_, Message> {
        let p = self.palette;
        let active: Vec<&SessionInfo> = self.snap.sessions.iter().collect();
        let summary = match active.len() {
            0 if !self.snap.backend_ok && !self.snap.nm_ok => tr("Kein VPN-Dienst erreichbar", "No VPN service available").to_string(),
            0 if !self.snap.backend_ok && self.snap.configs.is_empty() => trf!("{OPENVPN_SERVICE} nicht erreichbar", "{OPENVPN_SERVICE} not available"),
            0 => tr("Nicht verbunden", "Not connected").to_string(),
            1 => format!("{} · {}", active[0].name, active[0].status.label()),
            n => trf!("{n} Verbindungen aktiv", "{n} connections active"),
        };
        let (dot_color, dot_alpha) = match self.snap.overall_phase() {
            Phase::Idle => (p.gray, 1.0),
            ph @ (Phase::Busy | Phase::Auth) => (self.phase_color(ph), 0.35 + 0.65 * self.pulse),
            ph => (self.phase_color(ph), 1.0),
        };
        let dot = container(Space::new(8, 8)).style(th::circle(th::alpha(dot_color, dot_alpha)));

        let edition = crate::season::edition(today());

        row![
            column![
                mouse_area(svg(crate::icons::logo(edition, p.dark)).width(164).height(57)).on_press(Message::Celebrate),
                row![dot, text(summary).size(size::SUB).color(p.secondary)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            ]
            .spacing(8),
            horizontal_space(),
            self.icon_button(Icon::Plus, p.accent, Message::Backend(Command::PickImportFile)),
        ]
        .align_y(Alignment::Center)
        .padding([18, 20])
        .into()
    }

    fn icon_button(&self, icon: Icon, c: Color, msg: Message) -> Element<'_, Message> {
        button(center(glyph(icon, 16.0, c)).width(30).height(30))
            .padding(0)
            .style(th::tinted(c))
            .on_press(msg)
            .into()
    }

    fn body(&self) -> Element<'_, Message> {
        let p = self.palette;
        let mut col = column![].spacing(10).padding(iced::Padding { top: 0.0, right: 16.0, bottom: 20.0, left: 16.0 });

        if let Some(card) = self.update_card() {
            col = col.push(card);
        }
        for s in &self.snap.sessions {
            col = col.push(self.hero(s));
        }
        if !self.snap.sessions.is_empty() {
            col = col.push(Space::with_height(6));
        }

        col = col.push(self.search());
        for e in self.profile_sections() {
            col = col.push(e);
        }
        col = col.push(Space::with_height(6));
        col = col.push(section_label(tr("BEIM ANMELDEN", "AT LOGIN"), p));
        col = col.push(self.startup_control());
        col = col.push(
            text(tr("Wird beim Start der Sitzung automatisch verbunden.", "Connects by itself when your session starts."))
                .size(size::CAPTION)
                .color(p.secondary),
        );
        col = col.push(Space::with_height(6));
        col = col.push(section_label("WIREGUARD", p));
        col = col.push(self.wireguard_settings());
        col = col.push(
            text(tr("WireGuard-Profile laufen über NetworkManager. Weitere Optionen in ~/.config/monkeyone/settings.toml.", "WireGuard profiles run through NetworkManager. More options in ~/.config/monkeyone/settings.toml."))
                .size(size::CAPTION)
                .color(p.secondary),
        );
        col = col.push(Space::with_height(6));
        col = col.push(section_label("APP", p));
        col = col.push(self.app_settings());
        col = col.push(self.general());
        let mut footer = format!(
            "{OPENVPN_SERVICE} {}",
            if self.snap.backend_version.is_empty() { "–" } else { &self.snap.backend_version }
        );
        if self.snap.wireguard.enabled {
            footer.push_str(&format!(
                " · {WIREGUARD_SERVICE} {}",
                if self.snap.nm_version.is_empty() { "–" } else { &self.snap.nm_version }
            ));
        }
        col = col.push(
            container(
                text(trf!("{footer} · {} Profile", "{footer} · {} profiles"; self.snap.configs.len()))
                .size(size::CAPTION)
                .color(p.tertiary),
            )
            .center_x(Length::Fill)
            .padding([8, 0]),
        );

        scrollable(col)
            .style(th::scroll(p))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(6).scroller_width(6).margin(2),
            ))
            .height(Length::Fill)
            .into()
    }

    fn hero<'a>(&'a self, s: &'a SessionInfo) -> Element<'a, Message> {
        let p = self.palette;
        let phase = s.status.phase();
        let c = self.phase_color(phase);
        let animated = matches!(phase, Phase::Busy | Phase::Auth);
        let badge_color = if animated { th::alpha(c, 0.45 + 0.55 * self.pulse) } else { c };
        let badge_icon = match phase {
            Phase::Connected => Icon::ShieldCheck,
            Phase::Paused => Icon::Pause,
            Phase::Auth => Icon::Key,
            _ => Icon::Shield,
        };
        let badge = container(center(glyph(badge_icon, 22.0, Color::WHITE)))
            .width(44)
            .height(44)
            .style(th::circle(badge_color));

        let status_pill = container(text(s.status.label()).size(size::CAPTION).font(th::SEMIBOLD))
            .padding([2, 8])
            .style(th::pill(c));

        let top = row![
            badge,
            column![
                text(&s.name).size(size::HEADLINE).font(th::SEMIBOLD),
                row![status_pill, text(s.kind.label()).size(size::CAPTION).color(p.secondary)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            ]
            .spacing(4),
            horizontal_space(),
            button(glyph(Icon::List, 16.0, p.secondary))
                .padding(6)
                .style(th::plain(p.secondary, p))
                .on_press(Message::OpenLog(Some(s.name.clone()))),
            toggler(true)
                .on_toggle({
                    let cfg = s.config_path.clone();
                    move |on| Message::Toggle(cfg.clone(), on)
                })
                .size(24)
                .style(th::switch(p)),
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        let mut col = column![top].spacing(14);

        if matches!(phase, Phase::Connected | Phase::Paused) {
            col = col.push(self.traffic(s));
        } else if phase == Phase::Busy && s.status.minor != minor::CONN_DISCONNECTING {
            col = col.push(self.progress(s));
        } else if !s.status.message.is_empty() && phase == Phase::Error {
            col = col.push(text(&s.status.message).size(size::SUB).color(p.secondary));
        }

        if phase == Phase::Connected {
            if let Some(problem) = &s.link.problem {
                col = col.push(notice(problem.text(), p.orange));
            }
        }

        let mut actions = row![].spacing(8);
        if phase == Phase::Busy {
            actions = actions.push(action(Icon::List, tr("Protokoll", "Log"), p.label, Message::OpenLog(Some(s.name.clone()))));
        }
        if phase == Phase::Connected && s.kind == Kind::OpenVpn {
            actions = actions.push(action(Icon::Pause, "Pause", p.label, Message::Backend(Command::Pause(s.path.clone()))));
        }
        if phase == Phase::Paused {
            actions = actions.push(action(Icon::Play, tr("Fortsetzen", "Resume"), p.accent, Message::Backend(Command::Resume(s.path.clone()))));
        }
        if phase == Phase::Auth && s.status.minor == minor::CFG_REQUIRE_USER {
            // The sheet may have been dismissed with Esc → offer a way back.
            actions = actions.push(action(Icon::Key, tr("Anmelden", "Sign in"), p.accent, Message::Backend(Command::Restart(s.path.clone()))));
        }
        actions = actions.push(action(Icon::Restart, tr("Neu", "Reconnect"), p.label, Message::Backend(Command::Restart(s.path.clone()))));
        actions = actions.push(action(Icon::Power, tr("Trennen", "Disconnect"), p.red, Message::Backend(Command::Disconnect(s.path.clone()))));
        col = col.push(actions);

        container(col).padding(16).width(Length::Fill).style(th::hero(p, c)).into()
    }

    /// Where a connection attempt stands, and what holds it up.
    fn progress<'a>(&'a self, s: &'a SessionInfo) -> Element<'a, Message> {
        let p = self.palette;
        let mut where_ = vec![];
        if s.link.attempt > 1 {
            where_.push(trf!("Versuch {}", "Attempt {}"; s.link.attempt));
        }
        if !s.link.server.is_empty() {
            where_.push(s.link.server.clone());
        }
        let mut col = column![text(s.link.step.text()).size(size::SUB).font(th::MEDIUM)].spacing(3);
        if !where_.is_empty() {
            col = col.push(text(where_.join(" · ")).size(size::CAPTION).color(p.secondary));
        }
        let mut all = column![col].spacing(10);
        if let Some(problem) = &s.link.problem {
            all = all.push(notice(problem.text(), p.orange));
        }
        if s.link.step != Step::Start {
            all = all.push(self.traffic(s));
        }
        all.into()
    }

    /// Received, sent, time.
    fn traffic<'a>(&'a self, s: &'a SessionInfo) -> Element<'a, Message> {
        let p = self.palette;
        let since = if s.status.phase() == Phase::Busy { Some(s.created).filter(|t| *t > 0) } else { s.connected_since };
        let duration = since.map(|t| fmt_duration(self.now.saturating_sub(t))).unwrap_or_else(|| "–".into());
        row![
            stat(Icon::ArrowDown, tr("Empfangen", "Received"), fmt_bytes(s.bytes_in), p.blue, p),
            stat(Icon::ArrowUp, tr("Gesendet", "Sent"), fmt_bytes(s.bytes_out), p.indigo, p),
            stat(Icon::Clock, tr("Dauer", "Duration"), duration, p.orange, p),
        ]
        .spacing(8)
        .into()
    }

    fn search(&self) -> Element<'_, Message> {
        let p = self.palette;
        let input = text_input(tr("Profile durchsuchen", "Search profiles"), &self.query)
            .id(text_input::Id::new("search"))
            .on_input(Message::Query)
            .padding([8, 0])
            .size(size::BODY)
            .style(move |t, s| text_input::Style {
                background: Color::TRANSPARENT.into(),
                border: iced::Border::default(),
                ..th::field(p)(t, s)
            });
        let mut r = row![glyph(Icon::Search, 15.0, p.secondary), input]
            .spacing(8)
            .align_y(Alignment::Center);
        if !self.query.is_empty() {
            r = r.push(
                button(glyph(Icon::Close, 12.0, p.secondary))
                    .padding(4)
                    .style(th::plain(p.secondary, p))
                    .on_press(Message::Query(String::new())),
            );
        }
        container(r)
            .padding([0, 10])
            .style(move |_| container::Style {
                background: Some(p.fill.into()),
                border: iced::Border { radius: 10.0.into(), ..Default::default() },
                ..Default::default()
            })
            .into()
    }

    fn profile_sections(&self) -> Vec<Element<'_, Message>> {
        let p = self.palette;
        let q = self.query.trim().to_lowercase();
        if self.snap.configs.is_empty() {
            return vec![
                section_label(tr("PROFILE", "PROFILES"), p),
                container(
                    text(tr("Noch keine Profile. Importiere eine OpenVPN- (.ovpn) oder WireGuard-Datei (.conf) mit „+“.", "No profiles yet. Import an OpenVPN (.ovpn) or WireGuard file (.conf) with “+”."))
                        .size(size::BODY)
                        .color(p.secondary)
                        .center(),
                )
                .padding(18)
                .center_x(Length::Fill)
                .style(th::card(p))
                .into(),
            ];
        }
        if !q.is_empty() {
            let hits: Vec<&ConfigInfo> =
                self.snap.configs.iter().filter(|c| c.name.to_lowercase().contains(&q)).collect();
            if hits.is_empty() {
                return vec![
                    section_label(tr("ERGEBNISSE", "RESULTS"), p),
                    container(text(trf!("Keine Treffer für „{}“", "No results for “{}”"; self.query.trim())).size(size::BODY).color(p.secondary))
                        .padding(18)
                        .center_x(Length::Fill)
                        .style(th::card(p))
                        .into(),
                ];
            }
            return vec![section_label(tr("ERGEBNISSE", "RESULTS"), p), self.grouped_list(hits)];
        }

        let mut out = vec![];
        if self.snap.configs.len() > 6 {
            let mut recent: Vec<&ConfigInfo> =
                self.snap.configs.iter().filter(|c| c.last_used > 0).collect();
            recent.sort_by_key(|c| std::cmp::Reverse(c.last_used));
            recent.truncate(3);
            if !recent.is_empty() {
                out.push(section_label(tr("ZULETZT VERWENDET", "RECENTLY USED"), p));
                out.push(self.grouped_list(recent));
                out.push(Space::with_height(6).into());
            }
        }
        out.push(section_label(tr("ALLE PROFILE", "ALL PROFILES"), p));
        out.push(self.grouped_list(self.snap.configs.iter().collect()));
        out
    }

    fn grouped_list<'a>(&'a self, configs: Vec<&'a ConfigInfo>) -> Element<'a, Message> {
        let p = self.palette;
        let n = configs.len();
        let mut list = column![];
        for (i, c) in configs.into_iter().enumerate() {
            if i > 0 {
                list = list.push(row![
                    Space::with_width(58),
                    container(Space::new(Length::Fill, 1)).style(th::separator(p)).height(1),
                ]);
            }
            list = list.push(self.profile_row(c, i == 0, i + 1 == n));
        }
        container(list).style(th::card(p)).into()
    }

    fn profile_row<'a>(&'a self, c: &'a ConfigInfo, first: bool, last: bool) -> Element<'a, Message> {
        let p = self.palette;
        let session = self.snap.session_for_config(&c.path);
        let pending = self.pending.contains_key(&c.path);
        let on = session.is_some() || pending;
        let phase = session.map(|s| s.status.phase());

        let tile_color = match phase {
            Some(ph) => self.phase_color(ph),
            None if pending => th::alpha(p.orange, 0.45 + 0.55 * self.pulse),
            None => kind_color(c.kind, p),
        };
        let tile = container(center(glyph(kind_icon(c.kind), 16.0, Color::WHITE)))
            .width(30)
            .height(30)
            .style(th::tile(tile_color));

        let (subtitle, sub_color) = match session {
            Some(s) => (s.status.label().to_string(), self.phase_color(s.status.phase())),
            None if pending => (tr("Verbinden …", "Connecting …").to_string(), p.orange),
            None if self.snap.failures.contains_key(&c.path) => (tr("Verbindung fehlgeschlagen", "Connection failed").to_string(), p.red),
            None if c.last_used == 0 => (trf!("{} · noch nie benutzt", "{} · never used"; c.kind.label()), p.secondary),
            None => (trf!("{} · zuletzt {}", "{} · last used {}"; c.kind.label(), fmt_relative(c.last_used, self.now)), p.secondary),
        };

        let content = row![
            tile,
            column![
                text(&c.name).size(size::BODY).font(th::MEDIUM),
                text(subtitle).size(size::CAPTION).color(sub_color),
            ]
            .spacing(1)
            .width(Length::Fill),
            button(glyph(Icon::Info, 18.0, p.secondary))
                .padding(4)
                .style(th::plain(p.accent, p))
                .on_press(Message::OpenDetails(c.path.clone())),
            toggler(on)
                .on_toggle({
                    let cfg = c.path.clone();
                    move |v| Message::Toggle(cfg.clone(), v)
                })
                .size(22)
                .style(th::switch(p)),
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        button(content)
            .padding([9, 14])
            .width(Length::Fill)
            .style(th::row(p, first, last))
            .on_press(Message::OpenDetails(c.path.clone()))
            .into()
    }

    fn startup_control(&self) -> Element<'_, Message> {
        let p = self.palette;
        let current = self.snap.startup.as_str();
        let mut options: Vec<(String, String)> = vec![
            (String::new(), tr("Nichts", "Nothing").into()),
            ("RESTART".into(), tr("Zuletzt genutzt", "Last used").into()),
        ];
        if let Some(name) = current.strip_prefix("STARTNAME:") {
            options.push((current.to_string(), name.to_string()));
        }
        let segs = options.into_iter().map(|(value, label)| {
            let selected = value == current;
            button(center(text(label).size(size::SUB).font(if selected { th::SEMIBOLD } else { th::MEDIUM })).height(26))
                .padding([0, 8])
                .width(Length::Fill)
                .style(move |_, status| button::Style {
                    background: if selected {
                        Some(if p.dark { iced::color!(0x636366) } else { Color::WHITE }.into())
                    } else if matches!(status, button::Status::Hovered) {
                        Some(th::alpha(p.fill_strong, 0.5).into())
                    } else {
                        None
                    },
                    text_color: p.label,
                    border: iced::Border { radius: 7.0.into(), ..Default::default() },
                    shadow: if selected && !p.dark {
                        iced::Shadow {
                            color: Color { a: 0.12, ..Color::BLACK },
                            offset: iced::Vector::new(0.0, 1.0),
                            blur_radius: 3.0,
                        }
                    } else {
                        iced::Shadow::default()
                    },
                })
                .on_press(Message::SetStartup(value))
                .into()
        });
        container(row(segs).spacing(2))
            .padding(2)
            .style(move |_| container::Style {
                background: Some(p.fill.into()),
                border: iced::Border { radius: 9.0.into(), ..Default::default() },
                ..Default::default()
            })
            .into()
    }

    /// Only while there is something to do or to watch.
    fn update_card(&self) -> Option<Element<'_, Message>> {
        let p = self.palette;
        let (title, detail) = match &self.snap.update {
            Update::Ready { version, .. } => (trf!("{APP_NAME} {version} ist da", "{APP_NAME} {version} is here"), tr("Fertig geladen. Verbindungen bleiben beim Installieren bestehen.", "Downloaded and ready. Connections stay up while installing.").to_string()),
            Update::Manual { version, .. } => (trf!("{APP_NAME} {version} ist da", "{APP_NAME} {version} is here"), tr("Für dieses System gibt es das Update auf der Release-Seite.", "For this system, get the update from the release page.").into()),
            Update::Downloading { version, percent } => (trf!("{APP_NAME} {version} wird geladen", "Downloading {APP_NAME} {version}"), format!("{percent} %")),
            Update::Installing { version } => (trf!("{APP_NAME} {version} wird installiert", "Installing {APP_NAME} {version}"), tr("Die App startet danach neu.", "The app restarts afterwards.").into()),
            _ => return None,
        };
        let mut col = column![row![
            container(center(glyph(Icon::ArrowDown, 18.0, Color::WHITE))).width(36).height(36).style(th::tile(p.accent)),
            column![
                text(title).size(size::HEADLINE).font(th::SEMIBOLD),
                text(detail).size(size::SUB).color(p.secondary),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center)]
        .spacing(12);

        let button = |label: &'static str, strong: bool, cmd: Command| {
            let b = button(center(text(label).size(size::SUB).font(th::SEMIBOLD)).height(30))
                .width(Length::Fill)
                .on_press(Message::Backend(cmd));
            if strong { b.style(th::filled(p.accent)) } else { b.style(th::tinted(p.label)) }
        };
        match &self.snap.update {
            Update::Downloading { percent, .. } => {
                let bar = |portion: u16, c: Color| container(Space::new(Length::Fill, 4)).width(Length::FillPortion(portion.max(1))).style(th::circle(c));
                col = col.push(row![bar(u16::from(*percent), p.accent), bar(100 - u16::from(*percent), p.fill)]);
            }
            Update::Ready { .. } => {
                col = col.push(row![button(tr("Was ist neu?", "What’s new?"), false, Command::OpenReleasePage), button(tr("Installieren", "Install"), true, Command::InstallUpdate)].spacing(8));
            }
            Update::Manual { .. } => col = col.push(button(tr("Release-Seite öffnen", "Open release page"), true, Command::OpenReleasePage)),
            _ => {}
        }
        Some(container(col).padding(16).width(Length::Fill).style(th::hero(p, p.accent)).into())
    }

    fn app_settings(&self) -> Element<'_, Message> {
        let p = self.palette;
        let toggle_row = |label: &'static str, on: bool, set: fn(&mut crate::settings::AppSettings, bool)| {
            let app = self.snap.app.clone();
            row![
                text(label).size(size::BODY).width(Length::Fill),
                toggler(on)
                    .on_toggle(move |v| {
                        let mut app = app.clone();
                        set(&mut app, v);
                        Message::Backend(Command::SetApp(app))
                    })
                    .size(22)
                    .style(th::switch(p)),
            ]
            .padding([8, 14])
            .align_y(Alignment::Center)
        };
        container(column![
            toggle_row(tr("Updates automatisch laden", "Download updates automatically"), self.snap.app.auto_update, |a, v| a.auto_update = v),
            row![Space::with_width(14), container(Space::new(Length::Fill, 1)).style(th::separator(p)).height(1)],
            toggle_row(tr("Effekte und Feiertagsgrüße", "Effects and holiday greetings"), self.snap.app.effects, |a, v| a.effects = v),
        ])
        .style(th::card(p))
        .into()
    }

    fn wireguard_settings(&self) -> Element<'_, Message> {
        let p = self.palette;
        let w = self.snap.wireguard.clone();
        let toggle_row = |label: &'static str, on: bool, set: fn(&mut crate::settings::WireGuardSettings, bool)| -> Element<'_, Message> {
            let w = w.clone();
            row![
                text(label).size(size::BODY).width(Length::Fill),
                toggler(on)
                    .on_toggle(move |v| {
                        let mut w = w.clone();
                        set(&mut w, v);
                        Message::Backend(Command::SetWireGuard(w))
                    })
                    .size(22)
                    .style(th::switch(p)),
            ]
            .padding([8, 14])
            .align_y(Alignment::Center)
            .into()
        };
        let sep = || -> Element<'_, Message> {
            row![Space::with_width(14), container(Space::new(Length::Fill, 1)).style(th::separator(p)).height(1)].into()
        };
        let mut col = column![toggle_row(tr("WireGuard-Profile anzeigen", "Show WireGuard profiles"), w.enabled, |w, v| w.enabled = v)];
        if w.enabled && cfg!(target_os = "linux") {
            col = col
                .push(sep())
                .push(toggle_row(tr("Fremde NM-Verbindungen zeigen", "Show other NM connections"), w.show_foreign, |w, v| w.show_foreign = v))
                .push(sep())
                .push(toggle_row(tr("Volltunnel: alle DNS-Anfragen umleiten", "Full tunnel: all DNS through the VPN"), w.dns_capture_full_tunnel, |w, v| {
                    w.dns_capture_full_tunnel = v
                }))
                .push(sep())
                .push(toggle_row(tr("Neue Profile automatisch verbinden (NM)", "Auto-connect new profiles (NM)"), w.nm_autoconnect, |w, v| w.nm_autoconnect = v));
        }
        container(col).style(th::card(p)).into()
    }

    fn general(&self) -> Element<'_, Message> {
        let p = self.palette;
        let entry = |icon: Icon, tile: Color, label: &'static str, color: Color, msg: Message, first: bool, last: bool| -> Element<'_, Message> {
            button(
                row![
                    container(center(glyph(icon, 15.0, Color::WHITE))).width(28).height(28).style(th::tile(tile)),
                    text(label).size(size::BODY).font(th::MEDIUM).color(color),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([9, 14])
            .width(Length::Fill)
            .style(th::row(p, first, last))
            .on_press(msg)
            .into()
        };
        let sep = || -> Element<'_, Message> {
            row![Space::with_width(54), container(Space::new(Length::Fill, 1)).style(th::separator(p)).height(1)].into()
        };
        container(column![
            entry(Icon::Doc, p.accent, tr("Profil importieren …", "Import profile …"), p.label, Message::Backend(Command::PickImportFile), true, false),
            sep(),
            entry(Icon::List, p.orange, tr("Protokoll", "Log"), p.label, Message::OpenLog(None), false, false),
            sep(),
            entry(Icon::Info, p.gray, tr("Über MonkeyOne", "About MonkeyOne"), p.label, Message::About, false, false),
            sep(),
            entry(Icon::Power, p.red, tr("MonkeyOne beenden", "Quit MonkeyOne"), p.red, Message::Quit, false, true),
        ])
        .style(th::card(p))
        .into()
    }

    // --- log page --------------------------------------------------------------------

    fn log_page<'a>(&'a self, filter: Option<&'a str>) -> Element<'a, Message> {
        let p = self.palette;

        // Filter chips: "Alle" + every source seen in the log.
        let mut sources: Vec<&str> = Vec::new();
        for e in &self.log {
            if !sources.contains(&e.source.as_str()) {
                sources.push(&e.source);
            }
        }
        let chip = |label: String, value: Option<String>| -> Element<'a, Message> {
            let selected = value.as_deref() == filter;
            let c = if selected { p.accent } else { p.secondary };
            button(text(label).size(size::SUB).font(if selected { th::SEMIBOLD } else { th::MEDIUM }))
                .padding([4, 10])
                .style(move |t, st| {
                    let mut s = th::tinted(c)(t, st);
                    if selected {
                        s.background = Some(p.accent.into());
                        s.text_color = Color::WHITE;
                    }
                    s
                })
                .on_press(Message::OpenLog(value))
                .into()
        };
        let mut chips = row![chip(tr("Alle", "All").into(), None)].spacing(6);
        for src in sources {
            chips = chips.push(chip(src.to_string(), Some(src.to_string())));
        }

        let entries: Vec<&LogEntry> = self
            .log
            .iter()
            .filter(|e| filter.map_or(true, |f| e.source == f) && self.log_shows(e))
            .collect();
        let shown = &entries[entries.len().saturating_sub(600)..];

        let lines: Element<'a, Message> = if shown.is_empty() {
            container(
                text(tr("Noch keine Einträge. Sobald eine Verbindung aufgebaut wird, erscheint hier das Protokoll.", "No entries yet. The log appears here as soon as a connection starts."))
                    .size(size::SUB)
                    .color(p.secondary)
                    .center(),
            )
            .padding(24)
            .center_x(Length::Fill)
            .into()
        } else {
            let mut col = column![].spacing(3).padding([10, 12]);
            for e in shown {
                let color = match e.level {
                    LogLevel::Error => p.red,
                    LogLevel::Warn => p.orange,
                    LogLevel::Debug => p.secondary,
                    LogLevel::Info => p.label,
                };
                let mut line = row![text(fmt_clock(e.ts)).size(11).font(iced::Font::MONOSPACE).color(p.tertiary)]
                    .spacing(8);
                if filter.is_none() {
                    line = line.push(
                        text(&e.source)
                            .size(11)
                            .font(th::SEMIBOLD)
                            .color(if e.source == LOG_SOURCE { p.indigo } else { p.blue }),
                    );
                }
                line = line.push(
                    text(&e.text)
                        .size(11)
                        .font(iced::Font::MONOSPACE)
                        .color(color)
                        .width(Length::Fill),
                );
                col = col.push(line);
            }
            col.into()
        };

        let log_box = container(
            scrollable(lines)
                .id(log_id())
                .on_scroll(Message::LogScrolled)
                .style(th::scroll(p))
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new().width(6).scroller_width(6).margin(2),
                ))
                .height(Length::Fill),
        )
        .height(Length::Fill)
        .style(th::card(p));

        let small = |icon: Icon, label: &'a str, c: Color, msg: Message| -> Element<'a, Message> {
            button(
                center(
                    row![glyph(icon, 13.0, c), text(label).size(size::SUB).font(th::SEMIBOLD)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .height(30),
            )
            .width(Length::Fill)
            .style(th::tinted(c))
            .on_press(msg)
            .into()
        };

        column![
            row![
                button(
                    row![glyph(Icon::Back, 14.0, p.accent), text("VPN").size(size::BODY).font(th::MEDIUM)]
                        .spacing(4)
                        .align_y(Alignment::Center)
                )
                .padding([4, 8])
                .style(th::plain(p.accent, p))
                .on_press(Message::CloseLog),
                horizontal_space(),
                text(tr("Alle Details", "All details")).size(size::CAPTION).color(p.secondary),
                toggler(self.log_details).on_toggle(Message::LogDetails).size(18).style(th::switch(p)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text(tr("Protokoll", "Log")).size(size::LARGE_TITLE).font(th::BOLD),
                horizontal_space(),
                text(trf!("{} Einträge", "{} entries"; entries.len())).size(size::CAPTION).color(p.secondary),
            ]
            .align_y(Alignment::End),
            scrollable(chips)
                .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(0).scroller_width(0)))
                .width(Length::Fill),
        ]
        .push_maybe(self.log_summary(filter))
        .push(log_box)
        .push(
            row![
                small(Icon::Copy, tr("Kopieren", "Copy"), p.label, Message::CopyLog),
                small(Icon::Doc, tr("Logdatei", "Log file"), p.label, Message::Backend(Command::OpenLogFile)),
                small(Icon::Trash, tr("Leeren", "Clear"), p.red, Message::ClearLog),
            ]
            .spacing(8),
        )
        .spacing(10)
        .padding(iced::Padding { top: 12.0, right: 16.0, bottom: 16.0, left: 16.0 })
        .height(Length::Fill)
        .into()
    }

    /// Above the lines: the state of the connection the log is about.
    fn log_summary<'a>(&'a self, filter: Option<&'a str>) -> Option<Element<'a, Message>> {
        let p = self.palette;
        let session = match (filter, self.snap.sessions.as_slice()) {
            (Some(name), sessions) => sessions.iter().find(|s| s.name == name),
            (None, [only]) => Some(only),
            _ => None,
        };
        let Some(s) = session else {
            let config = self.snap.configs.iter().find(|c| Some(c.name.as_str()) == filter)?;
            return self.snap.failures.get(&config.path).map(|why| notice(failure_text(why), p.red));
        };

        let phase = s.status.phase();
        let state = if phase == Phase::Busy && s.link.step != Step::Start { s.link.step.text() } else { s.status.label() };
        let value = |label: &'static str, value: String| {
            row![text(label).size(size::CAPTION).color(p.secondary), horizontal_space(), text(value).size(size::CAPTION).font(th::MEDIUM)]
        };
        let mut col = column![text(state).size(size::SUB).font(th::SEMIBOLD).color(self.phase_color(phase))].spacing(4);
        if !s.link.server.is_empty() {
            col = col.push(value("Server", s.link.server.clone()));
        }
        if s.link.attempt > 0 {
            col = col.push(value(tr("Versuche", "Attempts"), s.link.attempt.to_string()));
        }
        let packets = |n: i64, bytes: i64| trf!("{n} Pakete · {}", "{n} packets · {}"; fmt_bytes(bytes));
        col = col
            .push(value(tr("Gelesen", "Read"), packets(s.packets_in, s.bytes_in)))
            .push(value(tr("Geschrieben", "Written"), packets(s.packets_out, s.bytes_out)));
        if let Some(problem) = &s.link.problem {
            col = col.push(Space::with_height(2)).push(notice(problem.text(), p.orange));
        }
        Some(container(col).padding([10, 12]).width(Length::Fill).style(th::card(p)).into())
    }

    // --- sheets --------------------------------------------------------------------

    fn sheet<'a>(&'a self, sheet: &'a Sheet) -> Element<'a, Message> {
        let p = self.palette;
        match sheet {
            Sheet::Credentials { req, values, remember } => {
                let mut col = column![
                    sheet_icon(Icon::Key, p.accent),
                    sheet_title(tr("Anmeldung erforderlich", "Sign-in needed")),
                    if req.retry {
                        sheet_text(tr("Die Anmeldung ist fehlgeschlagen. Bitte überprüfe deine Zugangsdaten.", "Sign-in failed. Please check your credentials.").into(), p.red)
                    } else {
                        sheet_text(trf!("„{}“ benötigt deine Zugangsdaten.", "“{}” needs your credentials."; req.config_name), p.secondary)
                    },
                ]
                .spacing(10)
                .align_x(Alignment::Center);

                let mut fields = column![].spacing(10);
                let n = req.fields.len();
                for (i, f) in req.fields.iter().enumerate() {
                    let value = values.get(i).map(String::as_str).unwrap_or("");
                    let mut input = text_input(&f.label, value)
                        .id(text_input::Id::new(format!("cred-{i}")))
                        .secure(f.masked)
                        .on_input(move |v| Message::CredInput(i, v))
                        .padding(10)
                        .size(size::BODY)
                        .style(th::field(p));
                    input = if i + 1 < n {
                        input.on_submit(Message::CredFocusNext(i))
                    } else {
                        input.on_submit(Message::CredSubmit)
                    };
                    fields = fields.push(
                        column![text(&f.label).size(size::SUB).font(th::MEDIUM).color(p.secondary), input].spacing(5),
                    );
                }
                col = col.push(Space::with_height(4)).push(fields);

                if req.fields.iter().any(|f| f.can_store) {
                    col = col.push(
                        row![
                            text(tr("Im Schlüsselbund sichern", "Save in keyring")).size(size::BODY),
                            horizontal_space(),
                            toggler(*remember).on_toggle(Message::CredRemember).size(22).style(th::switch(p)),
                        ]
                        .align_y(Alignment::Center),
                    );
                }
                col.push(Space::with_height(4))
                    .push(buttons(
                        (tr("Abbrechen", "Cancel"), Message::CredCancel, th::gray(p)),
                        (tr("Verbinden", "Connect"), Message::CredSubmit, th::filled(p.accent)),
                    ))
                    .into()
            }
            Sheet::Import { path, name } => {
                let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                column![
                    sheet_icon(Icon::Doc, p.accent),
                    sheet_title(tr("Profil importieren", "Import profile")),
                    sheet_text(file, p.secondary),
                    Space::with_height(4),
                    column![
                        text("Name").size(size::SUB).font(th::MEDIUM).color(p.secondary),
                        text_input(tr("Name des Profils", "Profile name"), name)
                            .id(text_input::Id::new("import-name"))
                            .on_input(Message::ImportName)
                            .on_submit(Message::ImportSubmit)
                            .padding(10)
                            .size(size::BODY)
                            .style(th::field(p)),
                    ]
                    .spacing(5),
                    Space::with_height(4),
                    buttons(
                        (tr("Abbrechen", "Cancel"), Message::Dismiss, th::gray(p)),
                        (tr("Importieren", "Import"), Message::ImportSubmit, th::filled(p.accent)),
                    ),
                ]
                .spacing(10)
                .align_x(Alignment::Center)
                .into()
            }
            Sheet::Details(path) => self.details(path),
            Sheet::ConfirmRemove { path, name } => column![
                sheet_icon(Icon::Trash, p.red),
                sheet_title(trf!("„{name}“ entfernen?", "Remove “{name}”?")),
                sheet_text(
                    if Kind::of_config(path) == Kind::WireGuard {
                        tr("Die Verbindung wird samt Schlüssel von diesem Rechner gelöscht. Das kann nicht rückgängig gemacht werden.", "The connection and its keys will be deleted from this computer. This can’t be undone.").into()
                    } else {
                        tr("Das Profil wird von diesem Rechner gelöscht, gespeicherte Passwörter werden entfernt. Das kann nicht rückgängig gemacht werden.", "The profile and its saved passwords will be deleted from this computer. This can’t be undone.").into()
                    },
                    p.secondary
                ),
                Space::with_height(6),
                buttons(
                    (tr("Abbrechen", "Cancel"), Message::Dismiss, th::gray(p)),
                    (tr("Entfernen", "Remove"), Message::RemoveConfirmed(path.clone()), th::filled(p.red)),
                ),
            ]
            .spacing(10)
            .align_x(Alignment::Center)
            .into(),
            Sheet::Alert { title, message } => column![
                sheet_icon(Icon::Info, p.orange),
                sheet_title(title.as_str()),
                sheet_text(message.clone(), p.secondary),
                Space::with_height(6),
                button(center(text("OK").font(th::SEMIBOLD)).height(36))
                    .width(Length::Fill)
                    .style(th::filled(p.accent))
                    .on_press(Message::Dismiss),
            ]
            .spacing(10)
            .align_x(Alignment::Center)
            .into(),
            Sheet::About => column![
                svg(crate::icons::app_icon()).width(72).height(72),
                sheet_title(APP_NAME),
                sheet_text(format!("Version {APP_VERSION}"), p.secondary),
                sheet_text(
                    tr("OpenVPN und WireGuard in einem Fenster.", "OpenVPN and WireGuard in one window.").into(),
                    p.label
                ),
                sheet_text(
                    format!(
                        "{OPENVPN_SERVICE} {} · {WIREGUARD_SERVICE} {}",
                        if self.snap.backend_version.is_empty() { tr("nicht verbunden", "not connected") } else { &self.snap.backend_version },
                        if self.snap.nm_version.is_empty() { tr("nicht verbunden", "not connected") } else { &self.snap.nm_version }
                    ),
                    p.secondary
                ),
                Space::with_height(2),
                self.links(),
                Space::with_height(2),
                sheet_text(self.update_status(), if matches!(self.snap.update, Update::Failed(_)) { p.red } else { p.label }),
                button(center(text(tr("Nach Updates suchen", "Check for updates")).font(th::SEMIBOLD)).height(36))
                    .width(Length::Fill)
                    .style(th::tinted(p.label))
                    .on_press_maybe((!matches!(self.snap.update, Update::Checking)).then_some(Message::Backend(Command::CheckForUpdate))),
                button(center(text(tr("Fertig", "Done")).font(th::SEMIBOLD)).height(36))
                    .width(Length::Fill)
                    .style(th::filled(p.accent))
                    .on_press(Message::Dismiss),
            ]
            .spacing(10)
            .align_x(Alignment::Center)
            .into(),
        }
    }

    fn links(&self) -> Element<'_, Message> {
        let p = self.palette;
        let links = [
            (tr("Webseite", "Website"), WEBSITE),
            (tr("Quellcode auf GitHub", "Source code on GitHub"), REPOSITORY),
            (tr("Was ist neu?", "What’s new?"), RELEASES),
            (tr("Fehler melden", "Report a problem"), NEW_ISSUE),
            (tr("Lizenz (AGPL-3.0)", "License (AGPL-3.0)"), LICENSE),
        ];
        let last = links.len() - 1;
        let mut list = column![];
        for (i, (label, url)) in links.into_iter().enumerate() {
            if i > 0 {
                list = list.push(row![
                    Space::with_width(14),
                    container(Space::new(Length::Fill, 1)).style(th::separator(p)).height(1),
                ]);
            }
            list = list.push(
                button(
                    row![text(label).size(size::BODY).width(Length::Fill), glyph(Icon::External, 14.0, p.secondary)]
                        .align_y(Alignment::Center),
                )
                .padding([8, 14])
                .width(Length::Fill)
                .style(th::row(p, i == 0, i == last))
                .on_press(Message::Backend(Command::OpenUrl(url))),
            );
        }
        container(list).style(th::card(p)).into()
    }

    fn update_status(&self) -> String {
        match &self.snap.update {
            Update::Unknown => tr("Noch nicht nach Updates gesucht", "Not checked for updates yet").into(),
            Update::Checking => tr("Sucht nach Updates …", "Checking for updates …").into(),
            Update::Current => tr("Du hast die neueste Version", "You have the latest version").into(),
            Update::Failed(e) => trf!("Suche nach Updates fehlgeschlagen: {e}", "Checking for updates failed: {e}"),
            Update::Downloading { version, .. } => trf!("{version} wird geladen", "Downloading {version}"),
            Update::Ready { version, .. } | Update::Manual { version, .. } => trf!("{version} ist verfügbar", "{version} is available"),
            Update::Installing { version } => trf!("{version} wird installiert", "Installing {version}"),
        }
    }

    fn details<'a>(&'a self, path: &'a str) -> Element<'a, Message> {
        let p = self.palette;
        let Some(c) = self.snap.configs.iter().find(|c| c.path == path) else {
            return text(tr("Profil nicht gefunden", "Profile not found")).into();
        };
        let session = self.snap.session_for_config(path);
        let status = session.map(|s| s.status.label()).unwrap_or(tr("Nicht verbunden", "Not connected"));
        let start_value = format!("STARTNAME:{}", c.name);
        let is_start = self.snap.startup == start_value;

        let info_row = |k: &'static str, v: String| -> Element<'a, Message> {
            row![
                text(k).size(size::BODY).color(p.secondary),
                horizontal_space(),
                text(v).size(size::BODY),
            ]
            .padding([9, 14])
            .into()
        };
        let sep = || -> Element<'a, Message> {
            container(Space::new(Length::Fill, 1)).style(th::separator(p)).height(1).into()
        };

        let mut info = column![
            info_row("Status", status.to_string()),
            sep(),
            info_row(tr("Zuletzt verwendet", "Last used"), fmt_relative(c.last_used, self.now)),
            sep(),
            info_row(tr("Importiert", "Imported"), fmt_date(c.imported)),
        ];
        if let Some(s) = session.filter(|s| !s.device.is_empty()) {
            info = info.push(sep()).push(info_row(tr("Netzwerkgerät", "Network device"), s.device.clone()));
        }
        if c.kind == Kind::WireGuard {
            info = info.push(sep()).push(info_row(tr("Verwaltet von", "Managed by"), WIREGUARD_SERVICE.into()));
        }

        let grouped = |content: Element<'a, Message>| {
            container(content).width(Length::Fill).style(move |_| container::Style {
                background: Some(p.fill.into()),
                border: iced::Border { radius: 10.0.into(), ..Default::default() },
                ..Default::default()
            })
        };

        let start_toggle = row![
            text(tr("Beim Anmelden verbinden", "Connect at login")).size(size::BODY),
            horizontal_space(),
            toggler(is_start)
                .on_toggle(move |on| Message::SetStartup(if on { start_value.clone() } else { String::new() }))
                .size(22)
                .style(th::switch(p)),
        ]
        .padding([6, 14])
        .align_y(Alignment::Center);

        let connect_label = if session.is_some() { tr("Trennen", "Disconnect") } else { tr("Verbinden", "Connect") };
        let connect_msg = Message::Toggle(c.path.clone(), session.is_none());
        let connect_style: Box<dyn Fn(&Theme, button::Status) -> button::Style> =
            if session.is_some() { Box::new(th::tinted(p.red)) } else { Box::new(th::filled(p.accent)) };

        column![
            row![
                container(center(glyph(kind_icon(c.kind), 20.0, Color::WHITE)))
                    .width(40)
                    .height(40)
                    .style(th::tile(session.map(|s| self.phase_color(s.status.phase())).unwrap_or(kind_color(c.kind, p)))),
                column![
                    text(&c.name).size(size::TITLE).font(th::BOLD),
                    text(trf!("{}-Profil", "{} profile"; c.kind.label())).size(size::SUB).color(p.secondary),
                ]
                .spacing(1),
                horizontal_space(),
                button(glyph(Icon::Close, 12.0, p.secondary))
                    .padding(8)
                    .style(th::gray(p))
                    .on_press(Message::Dismiss),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .push_maybe(self.snap.failures.get(path).filter(|_| session.is_none()).map(|why| notice(failure_text(why), p.red)))
        .push(grouped(info.into()))
        .push(grouped(start_toggle.into()))
        .push(
            button(center(text(tr("Protokoll ansehen", "Show log")).size(size::SUB).font(th::MEDIUM)).height(32))
                .width(Length::Fill)
                .style(th::tinted(p.label))
                .on_press(Message::OpenLog(Some(c.name.clone()))),
        )
        .push(
            button(center(text(connect_label).font(th::SEMIBOLD)).height(36))
                .width(Length::Fill)
                .style(move |t, s| connect_style(t, s))
                .on_press(connect_msg),
        )
        .push({
                let mut r = row![].spacing(8);
                if c.kind == Kind::OpenVpn {
                    r = r.push(
                        button(center(text(tr("Passwörter vergessen", "Forget passwords")).size(size::SUB).font(th::MEDIUM)).height(32))
                            .padding([0, 4])
                            .width(Length::Fill)
                            .style(th::tinted(p.orange))
                            .on_press(Message::Backend(Command::ForgetSecrets(c.path.clone()))),
                    );
                }
                r.push(
                    button(center(text(tr("Entfernen …", "Remove …")).size(size::SUB).font(th::MEDIUM)).height(32))
                        .width(Length::Fill)
                        .style(th::tinted(p.red))
                        .on_press(Message::AskRemove(c.path.clone())),
                )
        })
        .spacing(12)
        .into()
    }
}

// --- subscription source --------------------------------------------------------

fn ui_events() -> impl futures::Stream<Item = Message> {
    futures::stream::unfold(bridge::take_ui_receiver(), |rx| async move {
        let mut rx = rx?;
        let ev = rx.recv().await?;
        Some((Message::Ui(ev), Some(rx)))
    })
}

// --- small view helpers -----------------------------------------------------------

/// Today, for logo, greeting and effects. `MONKEY_DAY=2027-10-31` tries out another
/// day; the demo shows the original logo unless a day is given (debug builds only).
fn today() -> chrono::NaiveDate {
    #[cfg(debug_assertions)]
    match std::env::var("MONKEY_DAY").ok().and_then(|d| d.parse().ok()) {
        Some(day) => return day,
        None if std::env::var_os("MONKEY_DEMO").is_some() => return chrono::NaiveDate::from_ymd_opt(2027, 5, 20).unwrap(),
        None => {}
    }
    chrono::Local::now().date_naive()
}

fn greeting_bar<'a>(words: &'a str, color: Color) -> Element<'a, Message> {
    mouse_area(
        container(text(words).size(size::SUB).font(th::SEMIBOLD).color(Color::WHITE))
            .center_x(Length::Fill)
            .padding(6)
            .style(move |_| container::background(color)),
    )
    .on_press(Message::Celebrate)
    .into()
}

fn glyph<'a>(icon: Icon, s: f32, c: Color) -> Element<'a, Message> {
    svg(icon.handle())
        .width(s)
        .height(s)
        .style(move |_, _| svg::Style { color: Some(c) })
        .into()
}

fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::OpenVpn => Icon::Shield,
        Kind::WireGuard => Icon::Bolt,
    }
}

fn kind_color(kind: Kind, p: Palette) -> Color {
    match kind {
        Kind::OpenVpn => p.indigo,
        Kind::WireGuard => p.teal,
    }
}

fn section_label<'a>(label: &'a str, p: Palette) -> Element<'a, Message> {
    container(text(label).size(size::CAPTION).font(th::SEMIBOLD).color(p.secondary))
        .padding(iced::Padding { top: 4.0, right: 0.0, bottom: 0.0, left: 14.0 })
        .into()
}

fn stat<'a>(icon: Icon, label: &'a str, value: String, c: Color, p: Palette) -> Element<'a, Message> {
    container(
        column![
            row![glyph(icon, 11.0, c), text(label).size(size::CAPTION).color(p.secondary)]
                .spacing(4)
                .align_y(Alignment::Center),
            text(value).size(size::HEADLINE).font(th::SEMIBOLD),
        ]
        .spacing(3),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(th::alpha(p.fill, 0.8).into()),
        border: iced::Border { radius: 10.0.into(), ..Default::default() },
        ..Default::default()
    })
    .into()
}

/// What went wrong, in a tinted box.
fn notice<'a>(message: String, c: Color) -> Element<'a, Message> {
    container(text(message).size(size::SUB))
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(th::alpha(c, 0.14).into()),
            border: iced::Border { radius: 10.0.into(), ..Default::default() },
            ..Default::default()
        })
        .into()
}

fn failure_text(why: &str) -> String {
    if why.is_empty() { tr("Verbindung fehlgeschlagen", "Connection failed").into() } else { why.into() }
}

fn action<'a>(icon: Icon, label: &'a str, c: Color, msg: Message) -> Element<'a, Message> {
    button(
        center(
            row![glyph(icon, 13.0, c), text(label).size(size::SUB).font(th::SEMIBOLD)]
                .spacing(6)
                .align_y(Alignment::Center),
        )
        .height(32),
    )
    .padding([0, 6])
    .width(Length::Fill)
    .style(th::tinted(c))
    .on_press(msg)
    .into()
}

fn sheet_icon<'a>(icon: Icon, c: Color) -> Element<'a, Message> {
    container(center(glyph(icon, 26.0, c)))
        .width(54)
        .height(54)
        .style(th::circle(th::alpha(c, 0.15)))
        .into()
}

fn sheet_title<'a>(t: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(t).size(size::TITLE - 2).font(th::BOLD).center().into()
}

fn sheet_text<'a>(t: String, c: Color) -> Element<'a, Message> {
    text(t).size(size::SUB + 1).color(c).center().width(Length::Fill).into()
}

type StyleFn = Box<dyn Fn(&Theme, button::Status) -> button::Style>;

fn buttons<'a>(
    left: (&'a str, Message, impl Fn(&Theme, button::Status) -> button::Style + 'static),
    right: (&'a str, Message, impl Fn(&Theme, button::Status) -> button::Style + 'static),
) -> Element<'a, Message> {
    let l: StyleFn = Box::new(left.2);
    let r: StyleFn = Box::new(right.2);
    row![
        button(center(text(left.0).font(th::SEMIBOLD)).height(36))
            .width(Length::Fill)
            .style(move |t, s| l(t, s))
            .on_press(left.1),
        button(center(text(right.0).font(th::SEMIBOLD)).height(36))
            .width(Length::Fill)
            .style(move |t, s| r(t, s))
            .on_press(right.1),
    ]
    .spacing(10)
    .into()
}

fn log_id() -> scrollable::Id {
    scrollable::Id::new("log")
}

fn fmt_clock(ts: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|t| t.format("%H:%M:%S").to_string())
        .unwrap_or_default()
}

// --- formatting  ---------------------------------------------------

fn fmt_duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn fmt_relative(ts: u64, now: u64) -> String {
    if ts == 0 {
        return tr("noch nie", "never").into();
    }
    let d = now.saturating_sub(ts);
    match d {
        0..=59 => tr("gerade eben", "just now").into(),
        60..=3599 => ago(d / 60, ("Minute", "Minuten"), "minute"),
        3600..=86_399 => ago(d / 3600, ("Stunde", "Stunden"), "hour"),
        86_400..=172_799 => tr("gestern", "yesterday").into(),
        _ if d < 86_400 * 30 => ago(d / 86_400, ("Tag", "Tagen"), "day"),
        _ if d < 86_400 * 365 => ago(d / (86_400 * 30), ("Monat", "Monaten"), "month"),
        _ => ago(d / (86_400 * 365), ("Jahr", "Jahren"), "year"),
    }
}

/// "vor 3 Tagen" / "3 days ago"
fn ago(n: u64, de: (&str, &str), en: &str) -> String {
    if n == 1 {
        trf!("vor 1 {}", "1 {} ago"; if crate::lang::german() { de.0 } else { en })
    } else {
        trf!("vor {n} {}", "{n} {} ago"; if crate::lang::german() { de.1.to_string() } else { format!("{en}s") })
    }
}

fn fmt_date(ts: u64) -> String {
    if ts == 0 {
        return "–".into();
    }
    // Civil-from-days (Howard Hinnant), UTC is fine for a date.
    let days = (ts / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    trf!("{d:02}.{m:02}.{y}", "{y}-{m:02}-{d:02}")
}

/// `MONKEY_DEMO=hero|busy|creds|details|about|log|update` (debug builds only): fake state
/// for checking the design without touching real connections.
#[cfg(debug_assertions)]
mod demo {
    use super::*;
    use crate::diagnosis::{Link, Problem};

    fn mode() -> String {
        std::env::var("MONKEY_DEMO").unwrap_or_default()
    }

    /// A server that stays silent, or one that is connected.
    fn demo_link(minor: u32) -> Link {
        let server = "vpn.example.org:1194 (UDP)".to_string();
        if minor == minor::CONN_CONNECTED {
            return Link { attempt: 1, server, step: Step::Up, problem: None };
        }
        Link { attempt: 3, step: Step::Contacting, problem: Some(Problem::NoAnswer(server.clone())), server }
    }

    pub fn snapshot(s: Arc<Snapshot>) -> Arc<Snapshot> {
        let m = mode();
        let minor = match m.trim_end_matches("-wg") {
            "hero" | "details" => minor::CONN_CONNECTED,
            "busy" | "log" => minor::CONN_CONNECTING,
            "creds" => minor::CFG_REQUIRE_USER,
            "update" => {
                let mut snap = (*s).clone();
                snap.update = Update::Ready { version: "1.1.0".into(), page: String::new(), file: PathBuf::new(), sha256: String::new() };
                return Arc::new(snap);
            }
            _ => return s,
        };
        let want = if m.ends_with("-wg") { "Homeserver" } else { tr("Zentrale", "Head office") };
        let Some(c) = s.configs.iter().find(|c| c.name == want).or(s.configs.first()) else { return s };
        let busy = minor == minor::CONN_CONNECTING;
        let mut snap = (*s).clone();
        snap.sessions = vec![SessionInfo {
            kind: c.kind,
            path: "/demo".into(),
            config_path: c.path.clone(),
            name: c.name.clone(),
            status: Status { major: major::CONNECTION, minor, message: String::new() },
            bytes_in: if busy { 0 } else { 48_734_221 },
            bytes_out: if busy { 294 } else { 3_912_004 },
            packets_in: if busy { 0 } else { 41_877 },
            packets_out: if busy { 21 } else { 18_302 },
            link: demo_link(minor),
            created: if busy { now() - 27 } else { now() - 4000 },
            connected_since: Some(now() - 3742),
            device: "tun0".into(),
        }];
        Arc::new(snap)
    }

    pub fn log(app: &mut App) {
        if mode() != "log" {
            return;
        }
        let t = now() as i64 - 120;
        let started = trf!("{APP_NAME} {APP_VERSION} gestartet · OpenVPN3 v27.1", "{APP_NAME} {APP_VERSION} started · OpenVPN3 v27.1");
        let office = tr("Zentrale", "Head office");
        let no_answer = demo_link(minor::CONN_CONNECTING).problem.map(|p| p.text()).unwrap_or_default();
        let lines: [(&str, LogLevel, &str); 12] = [
            (LOG_SOURCE, LogLevel::Info, &started),
            (office, LogLevel::Info, tr("Verbindung wird aufgebaut", "Connecting")),
            (office, LogLevel::Info, tr("Status: Verbinden …", "Status: Connecting …")),
            (office, LogLevel::Debug, "Contacting vpn.example.org:1194 via UDP"),
            (office, LogLevel::Debug, "Waiting for server response"),
            (office, LogLevel::Info, tr("Gelesen: 0 Pakete (0 B) · Geschrieben: 9 Pakete (126 B)", "Read: 0 packets (0 B) · Written: 9 packets (126 B)")),
            (office, LogLevel::Debug, "Server poll timeout, trying next remote entry..."),
            (office, LogLevel::Warn, &no_answer),
            (office, LogLevel::Debug, "Resolving"),
            (office, LogLevel::Debug, "Contacting vpn.example.org:1194 via UDP"),
            (office, LogLevel::Debug, "Waiting for server response"),
            (office, LogLevel::Info, tr("Gelesen: 0 Pakete (0 B) · Geschrieben: 21 Pakete (294 B)", "Read: 0 packets (0 B) · Written: 21 packets (294 B)")),
        ];
        for (i, (src, level, text)) in lines.into_iter().enumerate() {
            app.log.push_back(LogEntry { ts: t + i as i64 * 3, source: src.into(), level, text: text.into() });
        }
        app.log_view = Some(None);
    }

    pub fn sheets(sheets: &mut Vec<Sheet>) {
        match mode().as_str() {
            "creds" => sheets.push(Sheet::Credentials {
                req: CredentialRequest {
                    session_path: "/demo".into(),
                    config_name: tr("Zentrale", "Head office").into(),
                    fields: vec![
                        CredentialField { label: "Auth Username".into(), masked: false, can_store: true, value: "demo".into() },
                        CredentialField { label: "Auth Password".into(), masked: true, can_store: true, value: String::new() },
                    ],
                    remember: true,
                    retry: false,
                },
                values: vec!["demo".into(), String::new()],
                remember: true,
            }),
            "about" => sheets.push(Sheet::About),
            _ => {}
        }
    }
}

// --- focus ----------------------------------------------------------------------

/// Like iced's `find_focused`, but always yields (None when nothing has focus),
/// so Tab can start at the first field.
fn find_focused() -> impl iced::advanced::widget::Operation<Option<iced::advanced::widget::Id>> {
    use iced::advanced::widget::operation::{Focusable, Operation, Outcome};
    use iced::advanced::widget::Id;
    use iced::Rectangle;

    struct FindFocused(Option<Id>);

    impl Operation<Option<Id>> for FindFocused {
        fn focusable(&mut self, state: &mut dyn Focusable, id: Option<&Id>) {
            if state.is_focused() && id.is_some() {
                self.0 = id.cloned();
            }
        }

        fn container(
            &mut self,
            _id: Option<&Id>,
            _bounds: Rectangle,
            operate_on_children: &mut dyn FnMut(&mut dyn Operation<Option<Id>>),
        ) {
            operate_on_children(self);
        }

        fn finish(&self) -> Outcome<Option<Id>> {
            Outcome::Some(self.0.clone())
        }
    }

    FindFocused(None)
}
