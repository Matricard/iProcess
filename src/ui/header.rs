//! Where the unified memory is.

use super::paint::breakdown;
use super::theme::{Palette, palette, regular, semibold};
use crate::model::{Model, memory_parts};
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

    let [apps, background, system, shared, packed] = memory_parts(&model.groups, m);
    let about_system = format!(
        "{}\n{} {}, {} {}.",
        tr(
            "The programs of macOS, and its kernel, which runs the Mac itself.",
            "Les programmes de macOS, et son noyau, qui fait marcher le Mac lui-même.",
        ),
        tr("Programs:", "Programmes :"),
        bytes(system.saturating_sub(m.system) as f32),
        tr("kernel:", "noyau :"),
        bytes(m.system as f32)
    );
    let compressed = format!(
        "{}\n{} {}.",
        tr(
            "Idle memory that macOS squeezed instead of writing it to disk.",
            "Mémoire inactive que macOS a tassée au lieu de l’écrire sur le disque.",
        ),
        tr("Holds, once unpacked:", "Contient, une fois déplié :"),
        bytes(m.compressed_original as f32)
    );
    let free = format!(
        "{}\n{} {}, {} {}.",
        tr(
            "What apps can still take. The cache holds files kept at hand, and macOS gives it back as soon as an app needs the space.",
            "Ce que les apps peuvent encore prendre. Le cache garde des fichiers sous la main, et macOS le rend dès qu’une app a besoin de place.",
        ),
        tr("Cache:", "Cache :"),
        bytes(m.cache as f32),
        tr("empty:", "vide :"),
        bytes(m.free as f32)
    );
    let parts = [
        (
            tr("Apps", "Apps"),
            apps,
            colors.blue,
            tr("The apps you open.", "Les apps que tu ouvres."),
        ),
        (
            tr("Background", "Arrière-plan"),
            background,
            colors.blue.lerp_to_gamma(colors.surface, 0.22),
            tr(
                "What runs for you without a window.",
                "Ce qui tourne pour toi sans fenêtre.",
            ),
        ),
        (
            tr("System", "Système"),
            system,
            colors.orange,
            about_system.as_str(),
        ),
        (
            tr("Shared", "Partagé"),
            shared,
            colors.blue.lerp_to_gamma(colors.surface, 0.5),
            tr(
                "In use, but macOS does not say by which process. Often shared by several of them.",
                "Utilisée, mais macOS ne dit pas par quel processus. Souvent partagée entre plusieurs.",
            ),
        ),
        (
            tr("Compressed", "Compressé"),
            packed,
            colors.aqua,
            compressed.as_str(),
        ),
        (
            tr("Free", "Libre"),
            m.cache + m.free,
            colors.free,
            free.as_str(),
        ),
    ];

    let area = rect.with_min_y(rect.top() + 46.0);
    breakdown(ui, area, &parts, |value| bytes(value as f32), colors);

    let cache = bytes(m.cache as f32);
    let swap = bytes(m.swap_used as f32);
    let gpu = bytes(model.sample.gpu_memory as f32);
    let note = if tr("en", "fr") == "fr" {
        format!(
            "{cache} de cache compris dans Libre  ·  {swap} de swap sur le disque  ·  {gpu} actifs côté GPU"
        )
    } else {
        format!(
            "Free includes {cache} of cache  ·  {swap} swapped to disk  ·  {gpu} active on the GPU"
        )
    };
    ui.painter().text(
        rect.left_bottom(),
        Align2::LEFT_BOTTOM,
        note,
        regular(12.0),
        colors.ink_3,
    );
}
