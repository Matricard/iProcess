//! Performance page: every measure on one timeline, next to the apps behind
//! any chosen moment.

use super::icons::Icons;
use super::list::can_close;
use super::paint::{Curve, area, cross, text_in};
use super::theme::{Palette, palette, regular, semibold};
use crate::model::{Culprit, HISTORY, INTERVAL, Item, Model, Resource, Series};
use crate::sys::host::Pressure;
use crate::sys::kill::Method;
use crate::sys::machine::Machine;
use crate::text::{ago, bytes, capacity, duration, percent, rate, tr};
use eframe::egui::{
    Align2, Color32, CursorIcon, Key, Mesh, Modifiers, Painter, Pos2, Rect, Role, Sense, Shape,
    Stroke, Ui, WidgetInfo, pos2, vec2,
};

const SIDE: f32 = 292.0;
const MARGIN: f32 = 20.0;
/// Names and current values, to the left of the curves.
const LABELS: f32 = 132.0;
const TIMES: f32 = 46.0;
const GAP: f32 = 16.0;
const ROW: f32 = 58.0;

#[derive(Default)]
pub struct Timeline {
    /// Whose culprits are listed.
    resource: Resource,
    /// The moment the user clicked. None follows the present.
    pinned: Option<u64>,
    /// The moment listed in the last frame.
    listed: Option<u64>,
}

/// One horizontal band of the timeline.
struct Lane<'a> {
    name: &'a str,
    value: String,
    detail: String,
    about: String,
    /// None for memory, which is drawn in layers.
    curve: Option<Curve<'a>>,
    resource: Option<Resource>,
    rect: Rect,
}

impl Timeline {
    /// Returns what the user asked to close.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        model: &Model,
        machine: &Machine,
        icons: &mut Icons,
    ) -> Option<(Item, Method)> {
        let last = model.moments.len().checked_sub(1)?;
        let colors = palette(ui);
        let all = ui.max_rect();
        let (main, side) = all.split_left_right_at_x(all.right() - SIDE);
        ui.painter()
            .vline(side.left(), side.y_range(), Stroke::new(1.0, colors.line));

        // A pinned moment slides left, then leaves with the oldest samples.
        let find = |id: u64| model.moments.iter().position(|m| m.id == id);
        let mut pinned = self.pinned.and_then(find);
        if ui.is_enabled() {
            let step = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            let (back, forth) = (step(Key::ArrowLeft), step(Key::ArrowRight));
            if back {
                pinned = Some(pinned.unwrap_or(last).saturating_sub(1));
            } else if forth {
                pinned = pinned.map(|i| i + 1).filter(|i| *i < last);
            }
            if step(Key::Escape) {
                pinned = None;
            }
        }

        let plot = Rect::from_min_max(
            pos2(main.left() + MARGIN + LABELS, main.top() + TIMES),
            pos2(main.right() - MARGIN, main.bottom() - MARGIN),
        );
        let lanes = lanes(plot, model, machine, &colors);
        let response = ui
            .interact(
                plot,
                ui.scope_id().with("timeline"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let step = plot.width() / (HISTORY - 1) as f32;
        let under = |x: f32| {
            let back = ((plot.right() - x) / step).round().max(0.0) as usize;
            last.checked_sub(back)
        };
        // Reacts as soon as the button goes down, then follows the pointer.
        if response.is_pointer_button_down_on()
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some(index) = under(pointer.x)
        {
            pinned = Some(index);
            let lane = lanes.iter().find(|l| l.rect.y_range().contains(pointer.y));
            if ui.input(|i| i.pointer.any_pressed())
                && let Some(resource) = lane.and_then(|l| l.resource)
            {
                self.resource = resource;
            }
        }
        let hovered = response.hover_pos().and_then(|p| under(p.x));

        show_times(ui.painter(), plot, pinned.map(|i| last - i), &colors);
        for lane in &lanes {
            show_lane(ui, lane, model, main.left() + MARGIN, &colors);
        }
        if let Some(index) = hovered.filter(|i| Some(*i) != pinned) {
            show_cursor(
                ui.painter(),
                plot,
                &lanes,
                model,
                index,
                colors.ink_3,
                &colors,
            );
        }
        if let Some(index) = pinned {
            // While the pointer reads another moment, only that one has labels.
            let reading = hovered.is_some_and(|i| i != index);
            let ink = colors.amber;
            if reading {
                let x = plot.right() - (last - index) as f32 * step;
                let line = Stroke::new(1.25, ink);
                ui.painter().vline(x, plot.y_range(), line);
            } else {
                show_cursor(ui.painter(), plot, &lanes, model, index, ink, &colors);
            }
        }
        self.pinned = pinned.map(|i| model.moments[i].id);
        self.show_side(ui, side, model, pinned, icons, &colors)
    }

    fn show_side(
        &mut self,
        ui: &mut Ui,
        side: Rect,
        model: &Model,
        pinned: Option<usize>,
        icons: &mut Icons,
        colors: &Palette,
    ) -> Option<(Item, Method)> {
        let inner = side.shrink2(vec2(18.0, MARGIN));
        let last = model.moments.len() - 1;
        // Rows must not change under a pointer that is about to click.
        let hold = ui.rect_contains_pointer(side.with_min_y(inner.top() + 100.0));
        let held = self
            .listed
            .filter(|_| hold)
            .and_then(|id| model.moments.iter().position(|m| m.id == id));
        let index = pinned.or(held).unwrap_or(last);
        let moment = &model.moments[index];
        self.listed = Some(moment.id);

        let when = match pinned {
            Some(index) => ago((last - index) * INTERVAL),
            None => tr("Right now", "En ce moment").to_owned(),
        };
        let p = ui.painter();
        p.text(
            inner.left_top(),
            Align2::LEFT_TOP,
            when,
            regular(12.0),
            colors.ink_2,
        );
        let (name, value) = headline(self.resource, model, pinned.unwrap_or(last));
        p.text(
            inner.left_top() + vec2(0.0, 18.0),
            Align2::LEFT_TOP,
            format!("{name} {} {value}", tr("at", "à")),
            semibold(22.0),
            colors.ink,
        );

        let tabs = Rect::from_min_size(
            inner.left_top() + vec2(0.0, 58.0),
            vec2(inner.width(), 30.0),
        );
        self.show_tabs(ui, tabs, colors);

        let culprits = &moment.top[self.resource as usize];
        let mut request = None;
        let mut y = tabs.bottom() + 8.0;
        let largest = culprits.first().map_or(1.0, |c| c.value);
        for culprit in culprits {
            let row = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), ROW));
            if show_culprit(
                ui,
                row,
                culprit,
                self.resource,
                largest,
                model,
                icons,
                colors,
            ) {
                request = Some((Item::Group(culprit.key), Method::Quit));
            }
            y += ROW;
        }
        let note = if culprits.is_empty() {
            tr("Nothing was using it.", "Rien ne s’en servait.")
        } else if self.resource == Resource::Disk {
            tr(
                "macOS does not tell what its own processes read and write.",
                "macOS ne dit pas ce que ses propres processus lisent et écrivent.",
            )
        } else {
            ""
        };
        let p = ui.painter();
        let galley = p.layout(note.to_owned(), regular(12.0), colors.ink_3, inner.width());
        p.galley(pos2(inner.left(), y + 12.0), galley, colors.ink_3);

        if pinned.is_some() {
            let rect = inner.with_min_y(inner.bottom() - 34.0);
            let label = tr("Back to live", "Revenir au direct");
            let button = ui
                .interact(rect, ui.scope_id().with("live"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            button.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            let fill = if button.hovered() {
                colors.line
            } else {
                colors.raised
            };
            let p = ui.painter();
            p.rect_filled(rect, 9.0, fill);
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                semibold(13.0),
                colors.ink,
            );
            if button.clicked() {
                self.pinned = None;
            }
        }
        request
    }

    fn show_tabs(&mut self, ui: &mut Ui, rect: Rect, colors: &Palette) {
        ui.painter().rect_filled(rect, 9.0, colors.raised);
        let width = (rect.width() - 6.0) / Resource::ALL.len() as f32;
        for (index, resource) in Resource::ALL.into_iter().enumerate() {
            let left = rect.left() + 3.0 + index as f32 * width;
            let tab = Rect::from_min_size(
                pos2(left, rect.top() + 3.0),
                vec2(width, rect.height() - 6.0),
            );
            let active = resource == self.resource;
            let name = name(resource);
            let response = ui
                .interact(tab, ui.scope_id().with(("tab", index)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, name));
            let p = ui.painter();
            if active {
                p.rect_filled(tab, 7.0, colors.free);
            }
            let ink = if active || response.hovered() {
                colors.ink
            } else {
                colors.ink_2
            };
            p.text(
                tab.center(),
                Align2::CENTER_CENTER,
                name,
                regular(12.0),
                ink,
            );
            if response.clicked() {
                self.resource = resource;
            }
        }
    }
}

/// Top of a scale without a natural limit. At least 1 MB/s, so that a few
/// stray bytes do not look like a storm.
pub fn peak(series: &Series) -> f32 {
    series.iter().copied().fold(1024.0 * 1024.0, f32::max)
}

fn name(resource: Resource) -> &'static str {
    match resource {
        Resource::Cpu => "CPU",
        Resource::Gpu => "GPU",
        Resource::Memory => tr("Memory", "Mémoire"),
        Resource::Disk => tr("Disk", "Disque"),
    }
}

fn amount(resource: Resource, value: f32) -> String {
    match resource {
        Resource::Cpu | Resource::Gpu => percent(value),
        Resource::Memory => bytes(value),
        Resource::Disk => rate(value),
    }
}

fn headline(resource: Resource, model: &Model, index: usize) -> (&'static str, String) {
    let value = match resource {
        Resource::Cpu => model.cpu[index],
        Resource::Gpu => model.gpu[index],
        Resource::Memory => model.moments[index].memory.iter().sum(),
        Resource::Disk => model.disk[index],
    };
    (name(resource), amount(resource, value))
}

fn lanes<'a>(plot: Rect, model: &'a Model, machine: &Machine, colors: &Palette) -> Vec<Lane<'a>> {
    let s = &model.sample;
    let m = &s.memory;
    let curve = |series: &'a Series, max: f32, format: fn(f32) -> String| {
        Some(Curve {
            series,
            span: HISTORY,
            max,
            color: colors.phosphor,
            format,
        })
    };
    let state = match m.pressure {
        Pressure::Normal => tr("fine", "à l’aise"),
        Pressure::Warning => tr("tight", "serrée"),
        Pressure::Critical => tr("full", "saturée"),
    };
    let mut about_cpu = vec![machine.chip.clone()];
    about_cpu.extend(machine.cores.iter().map(|kind| {
        let name = match kind.name.as_str() {
            "Efficiency" => tr("Efficiency", "Efficacité"),
            other => other,
        };
        format!("{} {} {name}", kind.count, tr("cores", "cœurs"))
    }));
    about_cpu.push(format!(
        "{} {}  ·  {} threads",
        s.processes.len(),
        tr("processes", "processus"),
        s.threads
    ));
    if let Some(uptime) = machine.uptime() {
        about_cpu.push(format!(
            "{} {}",
            tr("Up for", "Allumé depuis"),
            duration(uptime)
        ));
    }
    let about_gpu = machine.gpu_cores.map_or(machine.chip.clone(), |cores| {
        format!(
            "{}\n{cores} {}",
            machine.chip,
            tr("graphics cores", "cœurs graphiques")
        )
    });
    let two_ways = |a: &str, first: f32, b: &str, second: f32| {
        format!("{a} : {}\n{b} : {}", rate(first), rate(second))
    };

    let mut lanes = vec![
        Lane {
            name: "CPU",
            value: percent(s.cpu()),
            detail: format!("{} {}", s.cores.len(), tr("cores", "cœurs")),
            about: about_cpu.join("\n"),
            curve: curve(&model.cpu, 1.0, percent),
            resource: Some(Resource::Cpu),
            rect: plot,
        },
        Lane {
            name: "GPU",
            value: s.gpu.map_or("—".to_owned(), percent),
            detail: format!(
                "{} {}",
                bytes(s.gpu_memory as f32),
                tr("in use", "utilisés")
            ),
            about: about_gpu,
            curve: curve(&model.gpu, 1.0, percent),
            resource: Some(Resource::Gpu),
            rect: plot,
        },
        Lane {
            name: tr("Memory", "Mémoire"),
            value: bytes(m.used() as f32),
            detail: format!(
                "{} {} {}  ·  {state}",
                tr("of", "sur"),
                m.total >> 30,
                tr("GB", "Go")
            ),
            about: format!(
                "{} {}\n{} {}",
                bytes((m.cache + m.free) as f32),
                tr("available", "disponibles"),
                bytes(m.swap_used as f32),
                tr("swapped to disk", "de swap sur le disque")
            ),
            curve: None,
            resource: Some(Resource::Memory),
            rect: plot,
        },
        Lane {
            name: tr("Disk", "Disque"),
            value: rate(s.disk.0 + s.disk.1),
            detail: format!("{} {}", capacity(s.disk_space.0), tr("free", "libres")),
            about: format!(
                "{}  ·  {}\n{}",
                machine.drive.as_deref().unwrap_or(tr("Disk", "Disque")),
                capacity(s.disk_space.1),
                two_ways(
                    tr("Read", "Lecture"),
                    s.disk.0,
                    tr("Write", "Écriture"),
                    s.disk.1
                )
            ),
            curve: curve(&model.disk, peak(&model.disk), rate),
            resource: Some(Resource::Disk),
            rect: plot,
        },
        Lane {
            name: tr("Network", "Réseau"),
            value: rate(s.network.0 + s.network.1),
            detail: tr("received and sent", "reçu et envoyé").to_owned(),
            about: two_ways(
                tr("Received", "Reçu"),
                s.network.0,
                tr("Sent", "Envoyé"),
                s.network.1,
            ),
            curve: curve(&model.network, peak(&model.network), rate),
            resource: None,
            rect: plot,
        },
    ];
    // Memory gets more room: it has layers and a legend.
    let weight = |lane: &Lane| if lane.curve.is_none() { 1.6 } else { 1.0 };
    let unit = (plot.height() + GAP) / lanes.iter().map(weight).sum::<f32>();
    let mut top = plot.top();
    for lane in &mut lanes {
        let height = unit * weight(lane);
        lane.rect = Rect::from_min_size(pos2(plot.left(), top), vec2(plot.width(), height - GAP));
        top += height;
    }
    lanes
}

/// Vertical grid with its times, and the chosen moment on top.
fn show_times(p: &Painter, plot: Rect, pinned: Option<usize>, colors: &Palette) {
    let seconds = HISTORY * INTERVAL;
    // The curves span one interval less than the period they cover.
    let step = plot.width() / (HISTORY - 1) as f32;
    let x_of = |back: f32| (plot.right() - back * step).max(plot.left());
    let y = plot.top() - 23.0;
    let chosen = pinned.map(|back| x_of(back as f32));
    for time in (0..=seconds).step_by(10) {
        let x = x_of(time as f32 / INTERVAL as f32);
        let line = Stroke::new(1.0, colors.line.gamma_multiply(0.8));
        p.vline(x, plot.y_range(), line);
        // The labels at both ends are not centered: they reach further in.
        let reach = if time % seconds == 0 { 112.0 } else { 72.0 };
        if time % 30 != 0 || chosen.is_some_and(|c| (c - x).abs() < reach) {
            continue;
        }
        let (align, text) = match time {
            0 => (Align2::RIGHT_CENTER, tr("now", "maintenant").to_owned()),
            t if t == seconds => (Align2::LEFT_CENTER, short_time(t)),
            t => (Align2::CENTER_CENTER, short_time(t)),
        };
        p.text(pos2(x, y), align, text, regular(11.5), colors.ink_3);
    }
    if let (Some(x), Some(back)) = (chosen, pinned) {
        let half = 36.0;
        let x = x.clamp(plot.left() + half, plot.right() - half);
        let pill = Rect::from_center_size(pos2(x, y), vec2(2.0 * half, 23.0));
        p.rect_filled(pill, 7.0, colors.amber);
        p.text(
            pill.center(),
            Align2::CENTER_CENTER,
            short_time(back * INTERVAL),
            semibold(12.0),
            colors.on_amber,
        );
    }
}

fn short_time(seconds: usize) -> String {
    match (seconds / 60, seconds % 60) {
        (0, 0) => tr("now", "maintenant").to_owned(),
        (0, s) => format!("−{s} s"),
        (m, 0) => format!("−{m} min"),
        (m, s) => format!("−{m} min {s:02}"),
    }
}

fn show_lane(ui: &mut Ui, lane: &Lane, model: &Model, left: f32, colors: &Palette) {
    let p = ui.painter();
    let rect = lane.rect;
    let at = |y: f32| pos2(left, rect.top() + y);
    let line = |y: f32, text: &str, font, ink| {
        p.text(at(y), Align2::LEFT_TOP, text, font, ink);
    };
    line(0.0, lane.name, semibold(13.0), colors.ink);
    line(18.0, &lane.value, regular(21.0), colors.ink);
    line(45.0, &lane.detail, regular(11.5), colors.ink_2);
    let floor = Stroke::new(1.0, colors.line);
    p.hline(left..=rect.right(), rect.bottom(), floor);

    if let Some(curve) = &lane.curve {
        // The glow of an old green screen.
        for (width, strength) in [(7.0, 0.07), (4.0, 0.14)] {
            let glow = Stroke::new(width, curve.color.gamma_multiply(strength));
            p.line(curve.points(rect), glow);
        }
        area(p, rect, curve);
        if curve.max != 1.0 {
            // These two scales adapt: say what the top stands for.
            let top = format!("max {}", (curve.format)(curve.max));
            let corner = rect.left_top() + vec2(5.0, 0.0);
            p.text(corner, Align2::LEFT_TOP, top, regular(11.0), colors.ink_3);
        }
    } else {
        show_layers(p, rect, model, colors);
        for (index, (name, color)) in layers(colors).into_iter().enumerate() {
            let y = rect.top() + 72.0 + index as f32 * 17.0;
            if y + 12.0 > rect.bottom() {
                break;
            }
            let swatch = Rect::from_min_size(pos2(left, y + 2.0), vec2(9.0, 9.0));
            p.rect_filled(swatch, 2.0, color);
            let small = regular(11.5);
            let text = pos2(left + 14.0, y);
            p.text(text, Align2::LEFT_TOP, name, small.clone(), colors.ink_2);
            let now = model.moments.back().map_or(0.0, |m| m.memory[index]);
            p.text(
                pos2(left + LABELS - 10.0, y),
                Align2::RIGHT_TOP,
                bytes(now),
                small,
                colors.ink,
            );
        }
    }
    let label = Rect::from_min_max(at(0.0), pos2(rect.left() - 6.0, rect.top() + 62.0));
    let id = ui.scope_id().with(("about", lane.name));
    ui.interact(label, id, Sense::hover())
        .on_hover_text(&lane.about);
}

/// From the bottom up, in the same colors as on the Processes page.
fn layers(colors: &Palette) -> [(&'static str, Color32); 3] {
    [
        (tr("Apps", "Apps"), colors.blue),
        (tr("System", "Système"), colors.orange),
        (tr("Compressed", "Compressé"), colors.aqua),
    ]
}

fn show_layers(p: &Painter, rect: Rect, model: &Model, colors: &Palette) {
    let total = model.sample.memory.total.max(1) as f32;
    let count = model.moments.len();
    let step = rect.width() / (HISTORY - 1) as f32;
    let at = |index: usize, value: f32| {
        let x = rect.right() - (count - 1 - index) as f32 * step;
        pos2(x, rect.bottom() - value / total * rect.height())
    };
    let mut base = vec![0.0; count];
    for (layer, (_, color)) in layers(colors).into_iter().enumerate() {
        let mut mesh = Mesh::default();
        let mut edge: Vec<Pos2> = Vec::with_capacity(count);
        for (index, moment) in model.moments.iter().enumerate() {
            mesh.colored_vertex(at(index, base[index]), color.gamma_multiply(0.8));
            base[index] += moment.memory[layer];
            edge.push(at(index, base[index]));
            mesh.colored_vertex(edge[index], color.gamma_multiply(0.8));
        }
        for i in 0..count as u32 - 1 {
            mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
            mesh.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
        }
        p.add(Shape::mesh(mesh));
        // A gap in the color of the page keeps the layers apart.
        p.line(edge, Stroke::new(2.0, colors.surface));
    }
}

/// Vertical line across all lanes, with the value of each one.
fn show_cursor(
    p: &Painter,
    plot: Rect,
    lanes: &[Lane],
    model: &Model,
    index: usize,
    ink: Color32,
    colors: &Palette,
) {
    let back = model.moments.len() - 1 - index;
    let x = plot.right() - back as f32 * plot.width() / (HISTORY - 1) as f32;
    p.vline(x, plot.y_range(), Stroke::new(1.25, ink));
    for lane in lanes {
        let (point, text) = match &lane.curve {
            Some(curve) => (
                curve.at(lane.rect, index),
                (curve.format)(curve.series[index]),
            ),
            None => {
                let used = model.moments[index].memory.iter().sum::<f32>();
                let share = used / model.sample.memory.total.max(1) as f32;
                let y = lane.rect.bottom() - share * lane.rect.height();
                (pos2(x, y), bytes(used))
            }
        };
        p.circle(point, 4.5, ink, Stroke::new(2.0, colors.surface));
        let galley = p.layout_no_wrap(text, semibold(12.0), colors.ink);
        let size = galley.size() + vec2(14.0, 6.0);
        // On the left of the line when the right edge is too close.
        let left = if x + 12.0 + size.x > plot.right() {
            x - 12.0 - size.x
        } else {
            x + 12.0
        };
        let y = point.y.clamp(
            lane.rect.top() + size.y / 2.0,
            lane.rect.bottom() - size.y / 2.0 - 2.0,
        );
        let tag = Rect::from_min_size(pos2(left, y - size.y / 2.0), size);
        p.rect_filled(tag, 6.0, colors.free);
        p.galley(tag.min + vec2(7.0, 3.0), galley, colors.ink);
    }
}

/// Returns whether the user asked to close it.
#[allow(clippy::too_many_arguments)]
fn show_culprit(
    ui: &mut Ui,
    rect: Rect,
    culprit: &Culprit,
    resource: Resource,
    largest: f32,
    model: &Model,
    icons: &mut Icons,
    colors: &Palette,
) -> bool {
    let alive = model.groups.iter().find(|g| g.key == culprit.key);
    let icon = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(28.0, 28.0));
    icons.show(ui, icon, &culprit.path);

    let left = icon.right() + 10.0;
    let right = rect.right() - 26.0;
    let y = rect.center().y - 7.0;
    let p = ui.painter();
    let value = p.text(
        pos2(right, y),
        Align2::RIGHT_CENTER,
        amount(resource, culprit.value),
        semibold(13.0),
        colors.ink,
    );
    let state = match (alive, culprit.processes) {
        (None, _) => tr("Ended", "Terminé").to_owned(),
        (_, 1) => String::new(),
        (_, n) => n.to_string(),
    };
    let room = value.left() - left - if state.is_empty() { 8.0 } else { 62.0 };
    let ink = if alive.is_some() {
        colors.ink
    } else {
        colors.ink_2
    };
    let width = text_in(p, pos2(left, y), room, &culprit.name, regular(13.0), ink);
    let at = pos2(left + width + 6.0, y);
    p.text(at, Align2::LEFT_CENTER, state, regular(12.0), colors.ink_3);

    let track = Rect::from_min_max(pos2(left, y + 14.0), pos2(right, y + 18.0));
    let share = (culprit.value / largest.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
    p.rect_filled(track, 2.0, colors.free);
    let filled = track.with_max_x(track.left() + share * track.width());
    p.rect_filled(filled, 2.0, colors.amber);
    p.hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1.0, colors.line.gamma_multiply(0.7)),
    );

    if !alive.is_some_and(|group| can_close(&group.total)) {
        return false;
    }
    let center = pos2(rect.right() - 8.0, rect.center().y);
    let hit = Rect::from_center_size(center, vec2(24.0, 24.0));
    let id = ui.scope_id().with(("close", culprit.key));
    let button = ui.interact(hit, id, Sense::click());
    button.widget_info(|| {
        let label = format!("{} {}", tr("Quit", "Quitter"), culprit.name);
        WidgetInfo::labeled(Role::Button, true, label)
    });
    let p = ui.painter();
    let ink = if button.hovered() {
        p.rect_filled(hit, 6.0, colors.critical);
        Color32::WHITE
    } else {
        colors.ink_2
    };
    cross(p, center, 4.0, ink);
    button.on_hover_text(tr("Quit", "Quitter")).clicked()
}
