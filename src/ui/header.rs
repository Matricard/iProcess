//! Machine overview: where the unified memory is, then CPU, GPU, disk, network.

use super::paint::{Curve, curve};
use super::theme::{Palette, palette, regular, semibold};
use crate::model::{INTERVAL, Model};
use crate::sys::host::Pressure;
use crate::text::{bytes, percent, rate, tr};
use eframe::egui::{
    Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::collections::VecDeque;

const HEIGHT: f32 = 128.0;
/// Two minutes, so that a spike is easy to see.
const SPAN: usize = 120 / INTERVAL;

pub fn show(ui: &mut Ui, model: &Model) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let colors = palette(ui);
    let memory_width = (rect.width() * 0.5).max(400.0);
    let (memory, tiles) = rect.split_left_right_at_x(rect.left() + memory_width);
    show_memory(ui, memory.with_max_x(memory.right() - 28.0), model, &colors);
    show_tiles(ui, tiles, model, &colors);
}

fn show_memory(ui: &mut Ui, rect: Rect, model: &Model, colors: &Palette) {
    let m = &model.sample.memory;
    let used = bytes(m.used() as f32);
    let p = ui.painter();
    let title = p.text(
        rect.left_top(),
        Align2::LEFT_TOP,
        &used,
        semibold(28.0),
        colors.ink,
    );
    p.text(
        title.right_bottom() + vec2(8.0, -5.0),
        Align2::LEFT_BOTTOM,
        format!(
            "{} {}",
            tr("in use of", "utilisés sur"),
            bytes(m.total as f32)
                .replace([',', '.'], ".")
                .replace(".0", "")
        ),
        regular(13.0),
        colors.ink_2,
    );

    let (dot, state, hint) = match m.pressure {
        Pressure::Normal => (
            colors.good,
            tr("Memory is fine", "Mémoire à l’aise"),
            tr(
                "macOS has enough memory. Closing apps would not make it faster.",
                "macOS a assez de mémoire. Fermer des apps ne l’accélérerait pas.",
            ),
        ),
        Pressure::Warning => (
            colors.warning,
            tr("Memory is tight", "Mémoire serrée"),
            tr(
                "macOS is compressing and swapping. Closing a large app will help.",
                "macOS compresse et écrit sur le disque. Fermer une grosse app aidera.",
            ),
        ),
        Pressure::Critical => (
            colors.critical,
            tr("Memory is full", "Mémoire saturée"),
            tr(
                "Your Mac slows down. Close the largest apps below.",
                "Ton Mac ralentit. Ferme les plus grosses apps ci-dessous.",
            ),
        ),
    };
    let label = p.text(
        rect.right_top() + vec2(0.0, 13.0),
        Align2::RIGHT_CENTER,
        state,
        semibold(13.0),
        colors.ink,
    );
    p.circle_filled(label.left_center() - vec2(11.0, 0.0), 4.0, dot);
    ui.interact(
        label.expand2(vec2(18.0, 5.0)),
        ui.scope_id().with("pressure"),
        Sense::hover(),
    )
    .on_hover_text(hint);

    let parts: [(&str, u64, Color32, &str); 5] = [
        (
            tr("Apps", "Apps"),
            m.apps,
            colors.blue,
            tr(
                "Private memory of your apps and of background processes.",
                "Mémoire propre à tes apps et aux processus en arrière-plan.",
            ),
        ),
        (
            tr("System", "Système"),
            m.system,
            colors.orange,
            tr(
                "Kernel, drivers and firmware. It cannot be moved or compressed.",
                "Noyau, pilotes et firmware. Impossible à déplacer ou à compresser.",
            ),
        ),
        (
            tr("Compressed", "Compressé"),
            m.compressed,
            colors.aqua,
            tr(
                "Idle memory that macOS squeezed instead of writing it to disk.",
                "Mémoire inactive que macOS a tassée au lieu de l’écrire sur le disque.",
            ),
        ),
        (
            tr("Cache", "Cache"),
            m.cache,
            colors.cache,
            tr(
                "Files kept at hand. Given back as soon as an app needs the space.",
                "Fichiers gardés sous la main. Rendu dès qu’une app a besoin de place.",
            ),
        ),
        (
            tr("Free", "Libre"),
            m.free,
            colors.free,
            tr("Not used at all.", "Pas utilisé du tout."),
        ),
    ];

    let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 46.0), vec2(rect.width(), 18.0));
    let gap = 2.0;
    let space = bar.width() - gap * (parts.len() - 1) as f32;
    let mut x = bar.left();
    for (index, (name, value, color, about)) in parts.iter().enumerate() {
        let width = space * *value as f32 / m.total.max(1) as f32;
        let segment = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
        let mut corners = CornerRadius::ZERO;
        if index == 0 {
            (corners.nw, corners.sw) = (4, 4);
        }
        if index == parts.len() - 1 {
            (corners.ne, corners.se) = (4, 4);
        }
        ui.painter().rect_filled(segment, corners, *color);
        let mut tip = format!("{name} : {}\n{about}", bytes(*value as f32));
        if index == 2 {
            let original = bytes(m.compressed_original as f32);
            tip += &format!(
                "\n{} {original}.",
                tr("Holds, once unpacked:", "Contient, une fois déplié :")
            );
        }
        ui.interact(
            segment,
            ui.scope_id().with(("segment", index)),
            Sense::hover(),
        )
        .on_hover_text(&tip);

        let column = rect.width() / parts.len() as f32;
        let spot = pos2(rect.left() + column * index as f32, bar.bottom() + 12.0);
        let p = ui.painter();
        let swatch = Rect::from_min_size(spot + vec2(0.0, 3.0), vec2(9.0, 9.0));
        p.rect_filled(swatch, 2.0, *color);
        if index == 4 {
            p.rect_stroke(
                swatch,
                2.0,
                Stroke::new(1.0, colors.ink_3),
                StrokeKind::Inside,
            );
        }
        p.text(
            spot + vec2(14.0, 0.0),
            Align2::LEFT_TOP,
            *name,
            regular(12.0),
            colors.ink_2,
        );
        p.text(
            spot + vec2(14.0, 15.0),
            Align2::LEFT_TOP,
            bytes(*value as f32),
            semibold(13.0),
            colors.ink,
        );
        let area = Rect::from_min_size(spot, vec2(column - 4.0, 34.0));
        ui.interact(area, ui.scope_id().with(("legend", index)), Sense::hover())
            .on_hover_text(tip);
        x += width + gap;
    }

    let available = bytes((m.cache + m.free) as f32);
    let swap = bytes(m.swap_used as f32);
    let gpu = bytes(model.sample.gpu_memory as f32);
    let note = if tr("en", "fr") == "fr" {
        format!(
            "{available} disponibles  ·  {swap} de swap sur le disque  ·  {gpu} actifs côté GPU"
        )
    } else {
        format!("{available} available  ·  {swap} swapped to disk  ·  {gpu} active on the GPU")
    };
    ui.painter().text(
        rect.left_bottom(),
        Align2::LEFT_BOTTOM,
        note,
        regular(12.0),
        colors.ink_3,
    );
}

fn show_tiles(ui: &mut Ui, rect: Rect, model: &Model, colors: &Palette) {
    let s = &model.sample;
    let gap = vec2(24.0, 14.0);
    let size = (rect.size() - gap) / 2.0;
    let peak = |series: &VecDeque<f32>| {
        series
            .iter()
            .rev()
            .take(SPAN)
            .copied()
            .fold(1024.0 * 1024.0, f32::max)
    };
    let gpu = s.gpu.map_or("—".to_owned(), percent);
    type Tile<'a> = (&'a str, String, &'a VecDeque<f32>, f32, fn(f32) -> String);
    let tiles: [Tile; 4] = [
        ("CPU", percent(s.cpu()), &model.machine.cpu, 1.0, percent),
        ("GPU", gpu, &model.machine.gpu, 1.0, percent),
        (
            tr("Disk", "Disque"),
            rate(s.disk.0 + s.disk.1),
            &model.disk,
            peak(&model.disk),
            rate,
        ),
        (
            tr("Network", "Réseau"),
            rate(s.network.0 + s.network.1),
            &model.network,
            peak(&model.network),
            rate,
        ),
    ];
    for (index, (name, value, series, max, format)) in tiles.into_iter().enumerate() {
        let cell = vec2((index % 2) as f32, (index / 2) as f32);
        let origin: Pos2 = rect.min + cell * (size + gap);
        let tile = Rect::from_min_size(origin, size);
        let p = ui.painter();
        p.text(
            tile.left_top(),
            Align2::LEFT_TOP,
            name,
            regular(12.0),
            colors.ink_2,
        );
        p.text(
            tile.right_top(),
            Align2::RIGHT_TOP,
            value,
            semibold(13.0),
            colors.ink,
        );
        // Only the last two minutes: older samples would fall outside the tile.
        let recent = series
            .iter()
            .skip(series.len().saturating_sub(SPAN))
            .copied()
            .collect();
        let plot = tile.with_min_y(tile.top() + 20.0);
        curve(
            ui,
            plot,
            colors,
            &Curve {
                series: &recent,
                span: SPAN,
                max,
                color: colors.blue,
                format,
            },
        );
    }
}
