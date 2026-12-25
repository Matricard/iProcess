//! Where the unified memory is.

use super::paint::breakdown;
use super::theme::{Palette, palette, regular, semibold};
use crate::model::Model;
use crate::sys::host::Pressure;
use crate::text::{bytes, tr};
use eframe::egui::{Align2, Rect, Sense, Ui, vec2};

const HEIGHT: f32 = 128.0;

pub fn show(ui: &mut Ui, model: &Model) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let colors = palette(ui);
    show_memory(ui, rect, model, &colors);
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

    let compressed = format!(
        "{}\n{} {}.",
        tr(
            "Idle memory that macOS squeezed instead of writing it to disk.",
            "Mémoire inactive que macOS a tassée au lieu de l’écrire sur le disque.",
        ),
        tr("Holds, once unpacked:", "Contient, une fois déplié :"),
        bytes(m.compressed_original as f32)
    );
    let parts = [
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
            compressed.as_str(),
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

    let area = rect.with_min_y(rect.top() + 46.0);
    breakdown(ui, area, &parts, |value| bytes(value as f32), colors);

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
