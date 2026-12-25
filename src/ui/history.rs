//! History page: what each app downloaded and wrote to the SSD.

use super::icons::Icons;
use super::paint::{breakdown, chevron, right_text, segments, text_in};
use super::theme::{Palette, palette, regular, semibold};
use crate::history::{History, Summary, Usage};
use crate::text::{date, now, tr, volume};
use eframe::egui::{
    Align2, Color32, CursorIcon, Rect, Role, ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};
use std::time::{Duration, Instant};

const MARGIN: f32 = 20.0;
const ROW: f32 = 38.0;
const HEAD: f32 = 122.0;
/// Where the writes come from.
const SOURCES: f32 = 78.0;
const COLUMN: f32 = 250.0;
const VALUE: f32 = 80.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Measure {
    #[default]
    Downloaded,
    Written,
}

impl Measure {
    const ALL: [Self; 2] = [Self::Downloaded, Self::Written];

    fn of(self, usage: &Usage) -> u64 {
        match self {
            Self::Downloaded => usage.downloaded,
            Self::Written => usage.written,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Downloaded => tr("Downloaded", "Téléchargé"),
            Self::Written => tr("Written to the SSD", "Écrit sur le SSD"),
        }
    }

    fn color(self, colors: &Palette) -> Color32 {
        match self {
            Self::Downloaded => colors.phosphor,
            Self::Written => colors.amber,
        }
    }
}

#[derive(Default)]
pub struct Usages {
    /// All startups of the Mac, or only the current one.
    complete: bool,
    sort: Measure,
    /// Set by a first click on "Clear": a second one is needed.
    clearing: Option<Instant>,
}

impl Usages {
    /// Returns whether the user wants to clear the history.
    pub fn show(&mut self, ui: &mut Ui, history: &History, icons: &mut Icons) -> bool {
        let colors = palette(ui);
        let mut summary = if self.complete {
            history.complete()
        } else {
            history.since_startup()
        };
        // Too small to be displayed as anything but zero.
        summary
            .apps
            .retain(|(_, u)| u.downloaded.max(u.written) >= 1000);
        summary.apps.sort_by(|(a, x), (b, y)| {
            let by = |m: Measure| m.of(y).cmp(&m.of(x));
            let other = match self.sort {
                Measure::Downloaded => Measure::Written,
                Measure::Written => Measure::Downloaded,
            };
            by(self.sort).then(by(other)).then(a.cmp(b))
        });

        let area = ui.max_rect();
        let (head, list) = area.split_top_bottom_at_y(area.top() + HEAD);
        let inner = head.shrink2(vec2(MARGIN, 18.0));
        self.show_periods(ui, inner, &colors);
        show_totals(ui, inner, &summary, &colors);
        let clear = self.complete && self.show_clear(ui, inner, &colors);
        let (sources, list) = list.split_top_bottom_at_y(list.top() + SOURCES);
        show_sources(ui, sources.shrink2(vec2(MARGIN, 0.0)), &summary, &colors);

        let (header, rows) = list.split_top_bottom_at_y(list.top() + 28.0);
        self.show_header(ui, header, &colors);
        if summary.apps.is_empty() {
            ui.painter().text(
                rows.center_top() + vec2(0.0, 60.0),
                Align2::CENTER_CENTER,
                tr(
                    "Nothing yet. Apps appear here as they download or write.",
                    "Rien pour l’instant. Les apps s’ajoutent dès qu’elles téléchargent ou écrivent.",
                ),
                regular(14.0),
                colors.ink_2,
            );
            return clear;
        }
        let largest = Measure::ALL.map(|m| {
            let values = summary.apps.iter().map(|(_, u)| m.of(u));
            values.max().unwrap_or(0).max(1)
        });
        ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(rows), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::vertical()
                .auto_shrink(false)
                .id_salt("history")
                .show_rows(ui, ROW, summary.apps.len(), |ui, range| {
                    for (name, usage) in &summary.apps[range] {
                        show_row(ui, name, usage, largest, icons, &colors);
                    }
                });
        });
        clear
    }

    fn show_periods(&mut self, ui: &mut Ui, inner: Rect, colors: &Palette) {
        let names = [
            tr("Since startup", "Depuis l’allumage"),
            tr("Complete history", "Historique complet"),
        ];
        let active = Some(usize::from(self.complete));
        let tabs = Rect::from_min_size(inner.min, vec2(290.0, 30.0));
        if let Some(index) = segments(ui, tabs, "period", &names, active, colors) {
            self.complete = index == 1;
            self.clearing = None;
        }
    }

    fn show_clear(&mut self, ui: &mut Ui, inner: Rect, colors: &Palette) -> bool {
        let patience = Duration::from_secs(4);
        self.clearing = self.clearing.filter(|at| at.elapsed() < patience);
        let sure = self.clearing.is_some();
        let label = if sure {
            tr(
                "Click again to clear all",
                "Clique encore pour tout effacer",
            )
        } else {
            tr("Clear history", "Effacer l’historique")
        };
        let rect =
            Rect::from_min_size(pos2(inner.left(), inner.bottom() - 18.0), vec2(200.0, 20.0));
        let response = ui
            .interact(rect, ui.scope_id().with("clear"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let ink = if sure {
            colors.critical
        } else if response.hovered() {
            colors.ink
        } else {
            colors.ink_3
        };
        let at = rect.left_center();
        ui.painter()
            .text(at, Align2::LEFT_CENTER, label, regular(12.0), ink);
        if !response.clicked() {
            return false;
        }
        self.clearing = if sure { None } else { Some(Instant::now()) };
        ui.ctx().request_repaint_after(patience);
        sure
    }

    fn show_header(&mut self, ui: &mut Ui, rect: Rect, colors: &Palette) {
        let y = rect.center().y;
        let p = ui.painter();
        p.hline(rect.x_range(), rect.top(), Stroke::new(1.0, colors.line));
        p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, colors.line));
        p.text(
            pos2(rect.left() + MARGIN, y),
            Align2::LEFT_CENTER,
            "App",
            regular(12.0),
            colors.ink_2,
        );
        for (index, measure) in Measure::ALL.into_iter().enumerate() {
            let cell = cell(rect, index);
            let active = self.sort == measure;
            let response = ui
                .interact(cell, ui.scope_id().with(("sort", index)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let name = measure.name();
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, name));
            let (font, ink) = if active {
                (semibold(12.0), colors.ink)
            } else {
                (regular(12.0), colors.ink_2)
            };
            let width = right_text(ui.painter(), cell.right(), y, name, font, ink);
            if active {
                let at = pos2(cell.right() - width - 9.0, y);
                chevron(ui.painter(), at, true, ink);
            }
            if response.clicked() {
                self.sort = measure;
            }
        }
    }
}

/// The two figures of the period, above their columns.
fn show_totals(ui: &mut Ui, inner: Rect, summary: &Summary, colors: &Palette) {
    let totals = summary.totals;
    let figures = [
        (
            Measure::Downloaded,
            totals.received,
            format!(
                "{} {}",
                volume(summary.received_by_others),
                tr("without a known app", "sans app connue")
            ),
            tr(
                "Everything this Mac received, local network included. macOS does not tell which app it was for: iProcess counts that while it is open.",
                "Tout ce que ce Mac a reçu, réseau local compris. macOS ne dit pas pour quelle app : iProcess le compte quand il est ouvert.",
            ),
        ),
        (
            Measure::Written,
            totals.written,
            format!(
                "{} {}",
                volume(summary.written_by_apps),
                tr("by the apps below", "par les apps ci-dessous")
            ),
            tr(
                "Writing slowly wears an SSD. Reading does not, so it is not counted.",
                "Écrire use lentement un SSD. Lire ne l’use pas, donc ce n’est pas compté.",
            ),
        ),
    ];
    let wide = inner.expand2(vec2(MARGIN, 0.0));
    for (index, (measure, value, note, about)) in figures.into_iter().enumerate() {
        let cell = cell(wide, index)
            .with_min_y(inner.top())
            .with_max_y(inner.bottom());
        let p = ui.painter();
        let line = |y: f32, text: &str, font, ink| {
            let at = cell.right_top() + vec2(0.0, y);
            p.text(at, Align2::RIGHT_TOP, text, font, ink)
        };
        let name = line(0.0, measure.name(), regular(12.0), colors.ink_2);
        let dot = name.left_center() - vec2(10.0, 0.0);
        p.circle_filled(dot, 4.0, measure.color(colors));
        line(17.0, &volume(value), semibold(28.0), colors.ink);
        line(56.0, &note, regular(12.0), colors.ink_2);
        let id = ui.scope_id().with(("total", index));
        ui.interact(cell, id, Sense::hover()).on_hover_text(about);
    }
    let mut note = format!("{} {}", tr("Since", "Depuis le"), date(summary.since));
    let days = (now() - summary.since) as f32 / 86_400.0;
    if days >= 1.0 {
        let daily = |total: u64| volume((total as f32 / days) as u64);
        note += &format!(
            "  ·  {} {} {}, {} {}",
            tr("per day:", "par jour :"),
            daily(totals.received),
            tr("received", "reçus"),
            daily(totals.written),
            tr("written", "écrits")
        );
    }
    let at = inner.left_top() + vec2(0.0, 40.0);
    let p = ui.painter();
    p.text(at, Align2::LEFT_TOP, note, regular(12.0), colors.ink_2);
}

/// Where the writes come from. macOS keeps the share of each of its own
/// processes to itself, but tells what most of it is.
fn show_sources(ui: &mut Ui, rect: Rect, summary: &Summary, colors: &Palette) {
    let totals = summary.totals;
    let named = summary.written_by_apps + totals.swap + totals.upkeep;
    let parts = [
        (
            tr("Swap", "Swap"),
            totals.swap,
            colors.orange,
            tr(
                "Memory that did not fit in RAM, written to the SSD. It is most of kernel_task in Activity Monitor. Closing large apps reduces it.",
                "Mémoire qui déborde de la RAM et s’écrit sur le SSD. C’est l’essentiel de kernel_task dans le Moniteur d’activité. Fermer de grosses apps la réduit.",
            ),
        ),
        (
            tr("File system", "Gestion des fichiers"),
            totals.upkeep,
            colors.aqua,
            tr(
                "Names, places and dates of files, which the drive updates at each change.",
                "Noms, emplacements et dates des fichiers, que le disque met à jour à chaque changement.",
            ),
        ),
        (
            tr("Apps below", "Apps ci-dessous"),
            summary.written_by_apps,
            colors.blue,
            tr(
                "What the list below adds up to.",
                "Le total de la liste ci-dessous.",
            ),
        ),
        (
            tr("Closed apps and macOS", "Apps fermées et macOS"),
            totals.written.saturating_sub(named),
            colors.cache,
            tr(
                "Files written by apps closed before iProcess saw them, and by macOS processes such as launchd or mds_stores. Apple keeps their share to itself.",
                "Fichiers écrits par des apps fermées avant qu’iProcess les voie, et par des processus de macOS comme launchd ou mds_stores. Apple garde leur part pour lui.",
            ),
        ),
    ];
    breakdown(ui, rect, &parts, volume, colors);
}

fn cell(rect: Rect, index: usize) -> Rect {
    let back = (Measure::ALL.len() - 1 - index) as f32;
    let right = rect.right() - MARGIN - back * COLUMN;
    rect.with_min_x(right - COLUMN + 24.0).with_max_x(right)
}

fn show_row(
    ui: &mut Ui,
    name: &str,
    usage: &Usage,
    largest: [u64; 2],
    icons: &mut Icons,
    colors: &Palette,
) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let values = Measure::ALL.map(|m| m.of(usage));
    response.widget_info(|| {
        let [down, written] = values.map(volume);
        WidgetInfo::labeled(Role::Label, true, format!("{name}, {down}, {written}"))
    });
    if response.hovered() {
        let back = rect.shrink2(vec2(8.0, 1.0));
        ui.painter().rect_filled(back, 6.0, colors.hover);
    }
    let y = rect.center().y;
    let icon = Rect::from_center_size(pos2(rect.left() + MARGIN + 11.0, y), vec2(22.0, 22.0));
    icons.show(ui, icon, &usage.path);
    let left = icon.right() + 10.0;
    let p = ui.painter();
    let room = cell(rect, 0).left() - left - 16.0;
    text_in(p, pos2(left, y), room, name, regular(13.0), colors.ink);
    for (index, measure) in Measure::ALL.into_iter().enumerate() {
        let cell = cell(rect, index);
        let track = Rect::from_min_max(
            pos2(cell.left(), y - 2.5),
            pos2(cell.right() - VALUE, y + 2.5),
        );
        p.rect_filled(track, 2.5, colors.free);
        let value = values[index];
        let (text, ink) = if value < 1000 {
            ("0".to_owned(), colors.ink_3)
        } else {
            let share = value as f32 / largest[index] as f32;
            let width = (share * track.width()).max(3.0);
            let filled = track.with_max_x(track.left() + width);
            p.rect_filled(filled, 2.5, measure.color(colors));
            (volume(value), colors.ink)
        };
        right_text(p, cell.right(), y, &text, semibold(13.0), ink);
    }
}
