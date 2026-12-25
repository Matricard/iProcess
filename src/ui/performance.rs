//! Performance page: where the memory is, then every measure on one timeline.

use super::header;
use super::paint::{Curve, area};
use super::theme::{Palette, palette, regular, semibold};
use crate::model::{HISTORY, Model, Series};
use crate::sys::machine::Machine;
use crate::text::{bytes, capacity, duration, percent, rate, tr};
use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

const MARGIN: f32 = 20.0;
/// Names and current values, to the left of the curves.
const LABELS: f32 = 132.0;
const TIMES: f32 = 46.0;
const GAP: f32 = 16.0;

/// One horizontal band of the timeline.
struct Lane<'a> {
    name: &'a str,
    value: String,
    detail: String,
    about: String,
    curve: Curve<'a>,
    rect: Rect,
}

pub fn show(ui: &mut Ui, model: &Model, machine: &Machine) {
    let Some(last) = model.cpu.len().checked_sub(1) else {
        return;
    };
    let colors = palette(ui);
    let all = ui.max_rect();
    let head = all.shrink(MARGIN);
    let head = head.with_max_y(head.top() + header::HEIGHT);
    header::show(ui, head, model, &colors);
    let below = head.bottom() + 16.0;
    let line = Stroke::new(1.0, colors.line);
    ui.painter().hline(all.x_range(), below, line);

    let plot = Rect::from_min_max(
        pos2(all.left() + MARGIN + LABELS, below + TIMES),
        all.right_bottom() - vec2(MARGIN, MARGIN),
    );
    let lanes = lanes(plot, model, machine, &colors);
    let step = plot.width() / (HISTORY - 1) as f32;
    let pointer = ui
        .interact(plot, ui.scope_id().with("timeline"), Sense::hover())
        .hover_pos();
    // How many samples before the last one the pointer is.
    let back = pointer
        .map(|p| ((plot.right() - p.x) / step).round().max(0.0) as usize)
        .filter(|back| *back <= last);

    show_times(ui.painter(), plot, model.interval, back, &colors);
    for lane in &lanes {
        show_lane(ui, lane, all.left() + MARGIN, &colors);
    }
    if let Some(back) = back {
        show_cursor(ui.painter(), plot, &lanes, model, last - back, &colors);
    }
}

/// Top of a scale without a natural limit. At least 1 MB/s, so that a few
/// stray bytes do not look like a storm.
fn peak(series: &Series) -> f32 {
    series.iter().copied().fold(1024.0 * 1024.0, f32::max)
}

fn lanes<'a>(plot: Rect, model: &'a Model, machine: &Machine, colors: &Palette) -> Vec<Lane<'a>> {
    let s = &model.sample;
    let curve = |series: &'a Series, max: f32, format: fn(f32) -> String| Curve {
        series,
        span: HISTORY,
        max,
        color: colors.phosphor,
        format,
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
            rect: plot,
        },
    ];
    let unit = (plot.height() + GAP) / lanes.len() as f32;
    let mut top = plot.top();
    for lane in &mut lanes {
        lane.rect = Rect::from_min_size(pos2(plot.left(), top), vec2(plot.width(), unit - GAP));
        top += unit;
    }
    lanes
}

/// Vertical grid with its times, and the one under the pointer on top.
fn show_times(p: &Painter, plot: Rect, interval: usize, back: Option<usize>, colors: &Palette) {
    let seconds = HISTORY * interval;
    // The curves span one interval less than the period they cover.
    let step = plot.width() / (HISTORY - 1) as f32;
    let x_of = |back: f32| (plot.right() - back * step).max(plot.left());
    let y = plot.top() - 23.0;
    let chosen = back.map(|back| x_of(back as f32));
    for time in (0..=seconds).step_by(seconds / 12) {
        let x = x_of(time as f32 / interval as f32);
        let line = Stroke::new(1.0, colors.line.gamma_multiply(0.8));
        p.vline(x, plot.y_range(), line);
        // The labels at both ends are not centered: they reach further in.
        let reach = if time % seconds == 0 { 112.0 } else { 72.0 };
        if time % (seconds / 4) != 0 || chosen.is_some_and(|c| (c - x).abs() < reach) {
            continue;
        }
        let (align, text) = match time {
            0 => (Align2::RIGHT_CENTER, tr("now", "maintenant").to_owned()),
            t if t == seconds => (Align2::LEFT_CENTER, short_time(t)),
            t => (Align2::CENTER_CENTER, short_time(t)),
        };
        p.text(pos2(x, y), align, text, regular(11.5), colors.ink_3);
    }
    if let (Some(x), Some(back)) = (chosen, back) {
        let half = 36.0;
        let x = x.clamp(plot.left() + half, plot.right() - half);
        let pill = Rect::from_center_size(pos2(x, y), vec2(2.0 * half, 23.0));
        p.rect_filled(pill, 7.0, colors.amber);
        p.text(
            pill.center(),
            Align2::CENTER_CENTER,
            short_time(back * interval),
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

/// The glow of an old green screen.
fn glow(p: &Painter, points: &[Pos2], color: Color32) {
    for (width, strength) in [(7.0, 0.07), (4.0, 0.14)] {
        let stroke = Stroke::new(width, color.gamma_multiply(strength));
        p.line(points.to_vec(), stroke);
    }
}

fn show_lane(ui: &mut Ui, lane: &Lane, left: f32, colors: &Palette) {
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

    let curve = &lane.curve;
    glow(p, &curve.points(rect), curve.color);
    area(p, rect, curve);
    if curve.max != 1.0 {
        // These two scales adapt: say what the top stands for.
        let top = format!("max {}", (curve.format)(curve.max));
        let corner = rect.left_top() + vec2(5.0, 0.0);
        p.text(corner, Align2::LEFT_TOP, top, regular(11.0), colors.ink_3);
    }
    let label = Rect::from_min_max(at(0.0), pos2(rect.left() - 6.0, rect.top() + 62.0));
    let id = ui.scope_id().with(("about", lane.name));
    ui.interact(label, id, Sense::hover())
        .on_hover_text(&lane.about);
}

/// Vertical line across all lanes, with the value of each one.
fn show_cursor(
    p: &Painter,
    plot: Rect,
    lanes: &[Lane],
    model: &Model,
    index: usize,
    colors: &Palette,
) {
    let ink = colors.amber;
    let back = model.cpu.len() - 1 - index;
    let x = plot.right() - back as f32 * plot.width() / (HISTORY - 1) as f32;
    p.vline(x, plot.y_range(), Stroke::new(1.25, ink));
    for lane in lanes {
        let curve = &lane.curve;
        let point = curve.at(lane.rect, index);
        let text = (curve.format)(curve.series[index]);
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
