//! The window.

mod header;
mod history;
mod icons;
mod list;
mod paint;
mod performance;
mod rail;
mod settings;
mod theme;

use crate::history::History;
use crate::model::{Group, Item, Kind, Model};
use crate::sys::kill::{self, Method};
use crate::sys::machine::Machine;
use crate::sys::process::{ProcKey, Process};
use crate::sys::{Sampler, apps};
use crate::text::{bytes, now, tr};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Align, CentralPanel, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Panel, Rangef,
    Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand, WindowLevel, vec2,
};
use history::Usages;
use icons::Icons;
use list::List;
use rail::Page;
use settings::Settings;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often the history goes to disk. It is also saved when quitting.
const SAVE: Duration = Duration::from_secs(300);
/// How long an app gets to quit before we offer to force it.
const PATIENCE: Duration = Duration::from_secs(5);
const TITLE_BAR: f32 = 44.0;
const RAIL: f32 = 54.0;
/// Frame left visible to the right of the panel and below it.
const EDGE: f32 = 8.0;
const CORNER: u8 = 16;

/// Something the user asked to close.
#[derive(Clone)]
struct Target {
    name: String,
    /// The main process first.
    keys: Vec<ProcKey>,
    memory: u64,
    is_app: bool,
    is_model: bool,
}

struct Pending {
    target: Target,
    since: Instant,
}

struct Notice {
    text: String,
    /// Offers "Force quit" for this target.
    force: Option<Target>,
    since: Instant,
}

pub struct App {
    model: Arc<Mutex<Model>>,
    machine: Machine,
    page: Page,
    settings: Settings,
    usages: Usages,
    list: List,
    icons: Icons,
    confirm: Option<(Target, Method)>,
    pending: Vec<Pending>,
    notice: Option<Notice>,
}

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("iProcess")
            // Empty: keeps the bundle's own icon instead of egui's.
            .with_icon(egui::IconData::default())
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([940.0, 620.0])
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false),
        wgpu_options: small_footprint(),
        ..Default::default()
    };
    eframe::run_native(
        "iProcess",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}

/// A task manager should not be on its own list of memory hogs: keep few frames
/// in flight and let wgpu allocate small blocks.
fn small_footprint() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{SurfaceConfig, WgpuConfiguration, WgpuSetup};
    let mut options = WgpuConfiguration {
        surface: SurfaceConfig::LOW_LATENCY,
        ..Default::default()
    };
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        let describe = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..describe(adapter)
        });
    }
    options
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme::install(ctx);
        let machine = Machine::read();
        let settings = Settings::load();
        apply(ctx, &settings);
        let model = Arc::new(Mutex::new(Model {
            wanted_interval: settings.interval,
            history: History::load(machine.session.clone(), machine.started()),
            ..Default::default()
        }));
        let (shared, ctx) = (model.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut sampler = Sampler::new();
            let mut saved = Instant::now();
            loop {
                let start = Instant::now();
                let sample = sampler.sample();
                let running = apps::running_apps();
                let mut model = shared.lock().unwrap();
                model.update(sample, &running);
                if saved.elapsed() >= SAVE {
                    save(&model.history);
                    saved = Instant::now();
                }
                let interval = Duration::from_secs(model.interval as u64);
                drop(model);
                // Without a delay egui draws twice, and each drawing makes the
                // graphics driver hold over 200 MB for about a second.
                ctx.request_repaint_after(Duration::from_millis(1));
                std::thread::sleep(interval.saturating_sub(start.elapsed()));
            }
        });
        Self {
            model,
            machine,
            page: settings.start,
            settings,
            usages: Usages::default(),
            list: List::default(),
            icons: Icons::default(),
            confirm: None,
            pending: Vec::new(),
            notice: None,
        }
    }

    fn title_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let drag = ui.interact(rect, ui.scope_id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        rail::title(ui, rect);
    }

    /// Filters, each with its memory, and search.
    fn toolbar(&mut self, ui: &mut Ui, model: &Model) {
        ui.horizontal_centered(|ui| {
            let colors = theme::palette(ui);
            ui.spacing_mut().item_spacing.x = 2.0;
            for (kind, label) in [
                (None, tr("All", "Tout")),
                (Some(Kind::App), tr("Apps", "Apps")),
                (Some(Kind::Background), tr("Background", "Arrière-plan")),
                (Some(Kind::System), tr("System", "Système")),
            ] {
                let active = self.list.filter == kind;
                let (ink, fill) = if active {
                    (colors.ink, colors.raised)
                } else {
                    (colors.ink_2, egui::Color32::TRANSPARENT)
                };
                let memory = match kind {
                    // The list cannot show shared and compressed memory.
                    None => model.sample.memory.used(),
                    Some(kind) => {
                        let groups = model.groups.iter().filter(|g| g.kind == kind);
                        groups.map(|g| g.total.memory).sum()
                    }
                };
                let mut text = LayoutJob::default();
                let mut add = |part: &str, space, ink| {
                    let format = TextFormat::simple(theme::regular(13.0), ink);
                    text.append(part, space, format);
                };
                add(label, 0.0, ink);
                add(&bytes(memory as f32), 7.0, colors.ink_3);
                let button = egui::Button::new(text)
                    .selected(active)
                    .corner_radius(8)
                    .fill(fill);
                let mut response = ui.add(button);
                if kind.is_none() {
                    let m = &model.sample.memory;
                    response = response.on_hover_text(format!(
                        "{} {}\n{}\n{} {}\n{} {}",
                        tr("RAM in use, out of", "RAM utilisée, sur"),
                        bytes(m.total as f32),
                        tr("The list, plus:", "La liste, plus :"),
                        tr("Shared:", "Partagé :"),
                        bytes(m.shared as f32),
                        tr("Compressed:", "Compressé :"),
                        bytes(m.compressed as f32),
                    ));
                }
                if response.clicked() {
                    self.list.filter = kind;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let search = egui::TextEdit::singleline(&mut self.list.search)
                    .hint_text(tr("Name or PID", "Nom ou PID"))
                    .margin(Margin::symmetric(10, 5))
                    .desired_width(180.0);
                let search = ui.add(search);
                if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                    search.request_focus();
                }
                if search.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.list.search.clear();
                    search.surrender_focus();
                }
            });
        });
    }

    /// Unless told to always ask, quits right away when the app itself can ask about unsaved work, and
    /// asks first in every other case.
    fn request(&mut self, target: Target, method: Method) {
        if target.is_app && method == Method::Quit && !self.settings.confirm {
            self.close(target, method);
        } else {
            self.confirm = Some((target, method));
        }
    }

    fn close(&mut self, target: Target, method: Method) {
        self.notice = None;
        // Helpers follow their app when it quits by itself.
        let gentle_app = target.is_app && method == Method::Quit;
        let count = if gentle_app { 1 } else { target.keys.len() };
        let accepted = kill::close(target.keys[0], method);
        for key in &target.keys[1..count] {
            kill::close(*key, method);
        }
        if accepted || !kill::is_alive(target.keys[0]) {
            self.pending.retain(|p| p.target.keys[0] != target.keys[0]);
            self.pending.push(Pending {
                target,
                since: Instant::now(),
            });
        } else {
            let text = format!(
                "{} {}",
                tr("macOS refused to close", "macOS a refusé de fermer"),
                target.name
            );
            self.notice = Some(Notice {
                text,
                force: None,
                since: Instant::now(),
            });
        }
    }

    fn follow_pending(&mut self, ctx: &egui::Context) {
        let mut notice = None;
        self.pending.retain(|pending| {
            let Target {
                name, keys, memory, ..
            } = &pending.target;
            let (text, force) = if !kill::is_alive(keys[0]) {
                let memory = bytes(*memory as f32);
                let text = if tr("en", "fr") == "fr" {
                    format!("{name} est fermé. Il occupait {memory}.")
                } else {
                    format!("{name} is closed. It was using {memory}.")
                };
                (text, None)
            } else if pending.since.elapsed() > PATIENCE {
                let text = if tr("en", "fr") == "fr" {
                    format!("{name} est encore ouvert. Il attend peut-être une réponse.")
                } else {
                    format!("{name} is still open. It may be waiting for an answer.")
                };
                (text, Some(pending.target.clone()))
            } else {
                return true;
            };
            notice = Some(Notice {
                text,
                force,
                since: Instant::now(),
            });
            false
        });
        if notice.is_some() {
            self.notice = notice;
        }
        if !self.pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let outdated = |notice: &Notice| match &notice.force {
            // A question stays longer, unless the app has closed meanwhile.
            Some(target) => {
                !kill::is_alive(target.keys[0]) || notice.since.elapsed() > Duration::from_secs(30)
            }
            None => notice.since.elapsed() > Duration::from_secs(8),
        };
        if self.notice.as_ref().is_some_and(outdated) {
            self.notice = None;
        }
    }

    fn show_notice(&mut self, ui: &mut Ui) {
        let Some(notice) = &self.notice else { return };
        let mut force = None;
        ui.horizontal_centered(|ui| {
            ui.label(&notice.text);
            let danger = theme::palette(ui).critical;
            if let Some(target) = &notice.force
                && paint::button(ui, tr("Force quit", "Forcer à quitter"), Some(danger)).clicked()
            {
                force = Some(target.clone());
            }
        });
        if let Some(target) = force {
            self.notice = None;
            self.request(target, Method::Force);
        }
    }

    fn show_confirm(&mut self, ctx: &egui::Context) {
        let Some((target, method)) = &self.confirm else {
            return;
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("confirm"));
        let frame = Frame::window(&ctx.global_style()).inner_margin(20);
        let modal = modal.frame(frame).show(ctx, |ui| {
            let colors = theme::palette(ui);
            ui.set_width(360.0);
            let verb = match method {
                Method::Quit => tr("Quit", "Quitter"),
                Method::Force => tr("Force quit", "Forcer à quitter"),
            };
            ui.label(RichText::new(format!("{verb} {} ?", target.name)).font(theme::semibold(16.0)));
            ui.add_space(4.0);
            let mut about = match method {
                Method::Quit if target.is_app => tr(
                    "It can still ask about unsaved work.",
                    "L’app pourra encore te proposer d’enregistrer ton travail.",
                ),
                Method::Quit if target.is_model => tr(
                    "The model leaves memory. The app that loaded it may load it again.",
                    "Le modèle quitte la mémoire. L’app qui l’a chargé peut le recharger.",
                ),
                Method::Quit => tr(
                    "It is asked to stop cleanly. macOS restarts some background processes by itself.",
                    "Il s’arrêtera proprement. macOS relance lui-même certains processus d’arrière-plan.",
                ),
                Method::Force => tr(
                    "It stops at once. Unsaved work is lost.",
                    "Il s’arrête d’un coup. Le travail non enregistré est perdu.",
                ),
            }
            .to_owned();
            if target.keys.len() > 1 {
                let count = target.keys.len();
                about += &format!(" {} : {count}.", tr("Processes closed", "Processus fermés"));
            }
            ui.label(RichText::new(about).color(colors.ink_2));
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if paint::button(ui, verb, Some(colors.critical)).clicked() {
                    answer = Some(true);
                }
                if paint::button(ui, tr("Cancel", "Annuler"), None).clicked() {
                    answer = Some(false);
                }
            });
        });
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            answer = Some(true);
        } else if modal.should_close() {
            answer = answer.or(Some(false));
        }
        if let Some(yes) = answer
            && let Some((target, method)) = self.confirm.take()
            && yes
        {
            self.close(target, method);
        }
    }
}

fn find(model: &Model, item: Item) -> Option<(&Group, &Process)> {
    model.groups.iter().find_map(|group| match item {
        Item::Group(key) => (group.key == key).then_some((group, &group.total)),
        Item::Process(key) => group
            .members
            .iter()
            .find(|p| p.key == key)
            .map(|p| (group, p)),
    })
}

fn target(model: &Model, item: Item) -> Option<Target> {
    let (group, process) = find(model, item)?;
    let mut keys = vec![process.key];
    if matches!(item, Item::Group(_)) {
        let helpers = group
            .members
            .iter()
            .filter(|p| p.key != group.key && list::can_close(p));
        keys.extend(helpers.map(|p| p.key));
    }
    Some(Target {
        name: process.name.clone(),
        keys,
        memory: process.footprint(),
        is_app: group.kind == Kind::App && process.key == group.key,
        is_model: process.model.is_some(),
    })
}

fn apply(ctx: &egui::Context, settings: &Settings) {
    ctx.set_theme(settings.theme);
    let level = if settings.on_top {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    };
    ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
}

fn save(history: &History) {
    if let Err(error) = history.save() {
        eprintln!("The history could not be saved: {error}");
    }
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        save(&self.model.lock().unwrap().history);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        frame.set_traffic_lights_position(&ctx, Rangef::new(0.0, TITLE_BAR), 18.0);
        self.follow_pending(&ctx);

        let shared = self.model.clone();
        let mut model = shared.lock().unwrap();
        let colors = theme::palette(ui);
        let mut request = None;

        // While a question is open, the keyboard belongs to it.
        self.show_confirm(&ctx);

        // A dark frame holds the title and the rail; the content sits in a
        // rounded panel inside it.
        let window = ui.max_rect();
        ui.painter().rect_filled(window, 0.0, colors.shell);
        let (top, below) = window.split_top_bottom_at_y(window.top() + TITLE_BAR);
        let (left, right) = below.split_left_right_at_x(window.left() + RAIL);
        let panel = Rect::from_min_max(right.min, right.max - vec2(EDGE, EDGE));
        ui.scope_builder(UiBuilder::new().max_rect(top), |ui| self.title_bar(ui));
        if let Some(page) = rail::show(ui, left, self.page) {
            self.page = page;
        }
        ui.painter().rect(
            panel,
            CORNER,
            colors.surface,
            Stroke::new(1.0, colors.line),
            StrokeKind::Inside,
        );
        let inside = UiBuilder::new().max_rect(panel.shrink(1.0));
        let ui = &mut ui.new_child(inside);
        ui.set_clip_rect(panel.shrink(1.0));
        let base = Frame::new();

        if self.page == Page::Processes {
            Panel::top("toolbar")
                .exact_size(52.0)
                .frame(base.inner_margin(Margin {
                    left: 12,
                    right: 20,
                    ..Margin::ZERO
                }))
                .show_separator_line(false)
                .show(ui, |ui| self.toolbar(ui, &model));
        }
        if self.notice.is_some() {
            Panel::bottom("notice")
                .exact_size(44.0)
                .frame(
                    base.fill(colors.raised)
                        .corner_radius(CornerRadius {
                            sw: CORNER - 1,
                            se: CORNER - 1,
                            ..CornerRadius::ZERO
                        })
                        .inner_margin(Margin::symmetric(20, 0)),
                )
                .show(ui, |ui| self.show_notice(ui));
        }
        if self
            .list
            .selected
            .is_some_and(|item| find(&model, item).is_none())
        {
            self.list.selected = None;
        }
        CentralPanel::default().frame(base).show(ui, |ui| {
            if self.confirm.is_some() {
                ui.disable();
            }
            request = match self.page {
                Page::Processes => {
                    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                    self.list.show(ui, &model, &mut self.icons)
                }
                Page::Performance => {
                    performance::show(ui, &model, &self.machine);
                    None
                }
                Page::History => {
                    if self.usages.show(ui, &model.history, &mut self.icons) {
                        model.history.clear(now());
                        save(&model.history);
                    }
                    None
                }
                Page::Settings => {
                    let before = self.settings;
                    self.settings.show(ui);
                    if self.settings != before {
                        apply(&ctx, &self.settings);
                        model.wanted_interval = self.settings.interval;
                        if let Err(error) = self.settings.save() {
                            eprintln!("The settings could not be saved: {error}");
                        }
                    }
                    None
                }
            };
        });

        if let Some((item, method)) = request
            && let Some(target) = target(&model, item)
        {
            self.request(target, method);
        }
    }
}
