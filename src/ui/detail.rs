//! Side panel: everything about the selected app or process.

use super::icons::Icons;
use super::list::can_close;
use super::paint::{Curve, button, curve, text_in};
use super::theme::{palette, regular, semibold};
use crate::model::{Group, HISTORY, Item, Model, Track};
use crate::sys::kill::Method;
use crate::sys::process::Process;
use crate::text::{bytes, number, percent, rate, tr, watts};
use eframe::egui::{self, Align2, Rect, ScrollArea, Sense, Ui, vec2};

pub fn show(
    ui: &mut Ui,
    model: &Model,
    item: Item,
    group: &Group,
    process: &Process,
    icons: &mut Icons,
) -> Option<Method> {
    let colors = palette(ui);
    let mut action = None;
    let is_group = matches!(item, Item::Group(_));

    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    icons.show(
        ui,
        Rect::from_min_size(rect.min, vec2(36.0, 36.0)),
        &group.path,
    );
    let left = rect.min + vec2(46.0, 0.0);
    let width = rect.right() - left.x;
    text_in(
        ui.painter(),
        left + vec2(0.0, 10.0),
        width,
        &process.name,
        semibold(15.0),
        colors.ink,
    );
    let subtitle = if is_group && group.members.len() > 1 {
        format!("{} {}", group.members.len(), tr("processes", "processus"))
    } else {
        format!("PID {}", process.key.pid)
    };
    text_in(
        ui.painter(),
        left + vec2(0.0, 28.0),
        width,
        &subtitle,
        regular(12.0),
        colors.ink_2,
    );
    ui.add_space(8.0);

    if can_close(process) {
        ui.horizontal(|ui| {
            if button(ui, tr("Quit", "Quitter"), None).clicked() {
                action = Some(Method::Quit);
            }
            if button(ui, tr("Force quit", "Forcer à quitter"), None).clicked() {
                action = Some(Method::Force);
            }
        });
    } else {
        let why = if process.mine {
            tr(
                "Your session depends on it, so iProcess will not close it.",
                "Ta session en dépend : iProcess ne le ferme pas.",
            )
        } else {
            tr(
                "Belongs to macOS or another user, so iProcess cannot close it.",
                "Appartient à macOS ou à un autre utilisateur : iProcess ne peut pas le fermer.",
            )
        };
        ui.label(egui::RichText::new(why).color(colors.ink_2).size(12.0));
    }
    ui.add_space(10.0);

    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if let Some(track) = model.tracks.get(&item) {
            charts(ui, track, process);
        }
        facts(ui, model, group, process, is_group);
    });
    action
}

fn charts(ui: &mut Ui, track: &Track, process: &Process) {
    let colors = palette(ui);
    let peak = |series: &std::collections::VecDeque<f32>, floor: f32| {
        series.iter().copied().fold(floor, f32::max)
    };
    let charts = [
        (
            tr("Real memory", "Mémoire réelle"),
            bytes(process.memory as f32),
            &track.memory,
            peak(&track.memory, 1048576.0) * 1.15,
            bytes as fn(f32) -> String,
            72.0,
        ),
        (
            "CPU",
            percent(process.cpu),
            &track.cpu,
            peak(&track.cpu, 0.02) * 1.15,
            percent,
            44.0,
        ),
        (
            "GPU",
            percent(process.gpu),
            &track.gpu,
            peak(&track.gpu, 0.02) * 1.15,
            percent,
            44.0,
        ),
    ];
    for (name, value, series, max, format, height) in charts {
        let size = vec2(ui.available_width(), height + 22.0);
        let (_, rect) = ui.allocate_space(size);
        let p = ui.painter();
        p.text(
            rect.left_top(),
            Align2::LEFT_TOP,
            name,
            regular(12.0),
            colors.ink_2,
        );
        p.text(
            rect.right_top(),
            Align2::RIGHT_TOP,
            value,
            semibold(13.0),
            colors.ink,
        );
        let plot = rect.with_min_y(rect.top() + 20.0);
        let color = colors.blue;
        curve(
            ui,
            plot,
            &colors,
            &Curve {
                series,
                span: HISTORY,
                max,
                color,
                format,
            },
        );
        ui.add_space(8.0);
    }
    ui.label(
        egui::RichText::new(tr("Last 5 minutes", "5 dernières minutes"))
            .color(colors.ink_3)
            .size(11.0),
    );
    ui.add_space(8.0);
}

fn facts(ui: &mut Ui, model: &Model, group: &Group, process: &Process, is_group: bool) {
    let colors = palette(ui);
    let share = process.memory as f32 / model.sample.memory.total.max(1) as f32;
    let cores = process.cpu * model.sample.cores.len() as f32;
    let mut lines = vec![(
        tr("Share of the Mac’s memory", "Part de la mémoire du Mac"),
        percent(share),
    )];
    // Shared pages would be counted once per helper in a group's sum.
    if !is_group || group.members.len() == 1 {
        let label = tr("In RAM, shared included", "En RAM, partagé inclus");
        lines.push((label, bytes(process.resident as f32)));
    }
    if process.peak > 0 && !is_group {
        lines.push((
            tr("Highest ever", "Maximum atteint"),
            bytes(process.peak as f32),
        ));
    }
    if process.neural > 0 {
        lines.push(("Neural Engine", bytes(process.neural as f32)));
    }
    lines.push((tr("Busy cores", "Cœurs occupés"), number(cores)));
    if process.mine {
        lines.push((tr("Power", "Puissance"), watts(process.watts)));
        lines.push((tr("Disk", "Disque"), rate(process.disk)));
    }
    if let Some(parent) = (!is_group)
        .then_some(&group.name)
        .filter(|n| **n != process.name)
    {
        lines.push((tr("Part of", "Fait partie de"), parent.clone()));
    }
    for (name, value) in lines {
        let size = vec2(ui.available_width(), 24.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter();
        let label = p.text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            name,
            regular(12.0),
            colors.ink_2,
        );
        let room = rect.right() - label.right() - 10.0;
        let galley = p.layout_no_wrap(value.clone(), regular(13.0), colors.ink);
        let start = (rect.right() - galley.size().x).max(rect.right() - room);
        text_in(
            p,
            egui::pos2(start, rect.center().y),
            room + 1.0,
            &value,
            regular(13.0),
            colors.ink,
        );
        p.hline(
            rect.x_range(),
            rect.bottom(),
            egui::Stroke::new(1.0, colors.line),
        );
    }
    let path = if is_group { &group.path } else { &process.path };
    if !path.is_empty() {
        ui.add_space(10.0);
        let text = egui::RichText::new(path).color(colors.ink_3).size(11.0);
        ui.add(egui::Label::new(text).wrap().selectable(true));
    }
}
