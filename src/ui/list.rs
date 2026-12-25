//! The list of apps and processes.

use super::icons::Icons;
use super::paint::{chevron, cross, right_text, text_in};
use super::theme::{palette, regular, semibold};
use crate::model::{Column, Group, Item, Kind, Model, compare};
use crate::sys::kill::{Method, is_protected};
use crate::sys::process::Process;
use crate::text::{bytes, percent, rate, tr};
use eframe::egui::{
    self, Align2, CursorIcon, Key, Modifiers, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo, pos2,
    vec2,
};
use std::collections::{HashMap, HashSet};

const ROW: f32 = 30.0;
const CLOSE: f32 = 34.0;
const MARGIN: f32 = 20.0;
/// Columns after the name: which one, and how wide.
const COLUMNS: [(Column, f32); 5] = [
    (Column::Memory, 168.0),
    (Column::Packed, 92.0),
    (Column::Cpu, 72.0),
    (Column::Gpu, 72.0),
    (Column::Disk, 92.0),
];

pub struct List {
    pub filter: Option<Kind>,
    pub search: String,
    pub selected: Option<Item>,
    column: Column,
    reversed: bool,
    open: HashSet<Item>,
    /// Row order of the previous frame, kept while the pointer is moving.
    order: HashMap<Item, usize>,
    /// How far the list is scrolled.
    offset: f32,
}

impl Default for List {
    fn default() -> Self {
        Self {
            filter: None,
            search: String::new(),
            selected: None,
            column: Column::Memory,
            reversed: false,
            open: HashSet::new(),
            order: HashMap::new(),
            offset: 0.0,
        }
    }
}

struct Row<'a> {
    item: Item,
    process: &'a Process,
    group: &'a Group,
    child: bool,
}

impl Row<'_> {
    fn count(&self) -> usize {
        if matches!(self.item, Item::Group(_)) {
            self.group.members.len()
        } else {
            1
        }
    }
}

pub fn can_close(process: &Process) -> bool {
    process.mine
        && process.key.start != 0
        && process.key.pid != std::process::id() as i32
        && !is_protected(&process.name)
}

impl List {
    /// Shows the list. Returns the item to close, and how.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        model: &Model,
        icons: &mut Icons,
    ) -> Option<(Item, Method)> {
        self.show_header(ui);
        let area = ui.available_rect_before_wrap();
        // Rows must not slide under a pointer that is about to click.
        let hold = ui.input(|i| {
            i.pointer.hover_pos().is_some_and(|p| area.contains(p))
                && i.pointer.time_since_last_movement() < 2.0
        });
        let rows = self.rows(model, hold);
        self.order = rows
            .iter()
            .enumerate()
            .map(|(i, row)| (row.item, i))
            .collect();

        if rows.is_empty() {
            let colors = palette(ui);
            let text = if model.groups.is_empty() {
                tr("Reading processes…", "Lecture des processus…").to_owned()
            } else {
                format!(
                    "{} « {} »",
                    tr("Nothing matches", "Rien ne correspond à"),
                    self.search
                )
            };
            let at = area.center_top() + vec2(0.0, 60.0);
            ui.painter()
                .text(at, Align2::CENTER_CENTER, text, regular(14.0), colors.ink_2);
            return None;
        }

        let (moved, mut close) = self.keyboard(ui, &rows);
        let mut scroll = ScrollArea::vertical().auto_shrink(false);
        if let Some(index) = moved {
            // Bring the row into view only when it is outside.
            let top = index as f32 * ROW;
            if top < self.offset {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + ROW > self.offset + area.height() {
                scroll = scroll.vertical_scroll_offset(top + ROW - area.height());
            }
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let output = scroll
            .id_salt("rows")
            .show_rows(ui, ROW, rows.len(), |ui, range| {
                for row in &rows[range] {
                    if let Some(method) = self.show_row(ui, row, model, icons) {
                        close = Some((row.item, method));
                    }
                }
            });
        self.offset = output.state.clamped_offset().y;
        close
    }

    fn rows<'a>(&self, model: &'a Model, hold: bool) -> Vec<Row<'a>> {
        let needle = self.search.trim().to_lowercase();
        let matches = |p: &Process| {
            needle.is_empty()
                || p.name.to_lowercase().contains(&needle)
                || p.key.pid.to_string() == needle
        };
        let row = |item, process, group, child| Row {
            item,
            process,
            group,
            child,
        };
        let mut tops = Vec::new();
        for group in &model.groups {
            if self.filter.is_some_and(|kind| kind != group.kind) {
                continue;
            }
            if matches(&group.total) || group.members.iter().any(matches) {
                tops.push(row(Item::Group(group.key), &group.total, group, false));
            }
        }
        self.sort(&mut tops, hold);
        let mut rows = Vec::with_capacity(tops.len());
        for top in tops {
            let (group, item) = (top.group, top.item);
            rows.push(top);
            // When only a helper matches the search, show that helper: closing
            // the whole app instead would be an easy mistake.
            let reveal = !needle.is_empty() && !matches(&group.total);
            if (reveal || self.open.contains(&item)) && group.members.len() > 1 {
                let mut children: Vec<_> = group
                    .members
                    .iter()
                    .filter(|p| !reveal || matches(p))
                    .map(|p| row(Item::Process(p.key), p, group, true))
                    .collect();
                self.sort(&mut children, hold);
                rows.append(&mut children);
            }
        }
        rows
    }

    fn sort(&self, rows: &mut [Row], hold: bool) {
        rows.sort_by(|a, b| compare(self.column, self.reversed, a.process, b.process));
        if hold {
            rows.sort_by_key(|row| self.order.get(&row.item).copied().unwrap_or(usize::MAX));
        }
    }

    /// Returns the row to scroll to, and the item to close.
    fn keyboard(&mut self, ui: &Ui, rows: &[Row]) -> (Option<usize>, Option<(Item, Method)>) {
        if ui.ctx().egui_wants_keyboard_input() {
            return (None, None);
        }
        let current = rows.iter().position(|row| Some(row.item) == self.selected);
        let press = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let target = if press(Key::ArrowDown) {
            Some(current.map_or(0, |i| (i + 1).min(rows.len() - 1)))
        } else if press(Key::ArrowUp) {
            Some(current.map_or(0, |i| i.saturating_sub(1)))
        } else {
            None
        };
        if let Some(index) = target {
            self.selected = Some(rows[index].item);
        }
        let mut close = None;
        if let Some(row) = current.map(|i| &rows[i]) {
            if press(Key::ArrowRight) && row.count() > 1 {
                self.open.insert(row.item);
            }
            if press(Key::ArrowLeft) {
                self.open.remove(&row.item);
            }
            let delete = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Backspace));
            if delete && can_close(row.process) {
                close = Some((row.item, Method::Quit));
            }
        }
        if press(Key::Escape) {
            self.selected = None;
        }
        (target, close)
    }

    fn show_header(&mut self, ui: &mut Ui) {
        let colors = palette(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let mut header = |column: Column, cell: Rect, left: bool| {
            let (label, about) = title(column);
            let response = ui
                .interact(cell, ui.scope_id().with(("header", label)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(about);
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            let active = self.column == column;
            if response.clicked() {
                self.reversed = active && !self.reversed;
                self.column = column;
                self.order.clear();
            }
            let ink = if active || response.hovered() {
                colors.ink
            } else {
                colors.ink_2
            };
            let font = if active {
                semibold(12.0)
            } else {
                regular(12.0)
            };
            let p = ui.painter();
            let text = if left {
                p.text(cell.left_center(), Align2::LEFT_CENTER, label, font, ink)
            } else {
                p.text(cell.right_center(), Align2::RIGHT_CENTER, label, font, ink)
            };
            if active {
                let x = if left {
                    text.right() + 9.0
                } else {
                    text.left() - 9.0
                };
                let up = self.reversed != (column == Column::Name);
                let tip = if up { -2.0 } else { 2.0 };
                let points = [vec2(-3.0, -tip), vec2(0.0, tip), vec2(3.0, -tip)];
                let stroke = egui::Stroke::new(1.5, ink);
                p.line(
                    points.map(|v| pos2(x, cell.center().y) + v).to_vec(),
                    stroke,
                );
            }
        };
        let (name, cells) = layout(rect);
        header(Column::Name, name, true);
        for ((column, _), cell) in COLUMNS.iter().zip(cells) {
            header(*column, cell, false);
        }
        let line = egui::Stroke::new(1.0, colors.line);
        ui.painter().hline(rect.x_range(), rect.bottom(), line);
    }

    /// Returns how to close the row's item, when asked to.
    fn show_row(
        &mut self,
        ui: &mut Ui,
        row: &Row,
        model: &Model,
        icons: &mut Icons,
    ) -> Option<Method> {
        let colors = palette(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let id = egui::Id::unique(("row", row.item));
        let response = ui.interact(rect, id, Sense::click());
        let selected = self.selected == Some(row.item);
        let expandable = !row.child && row.count() > 1;
        let process = row.process;
        response.widget_info(|| {
            let label = format!("{}, {}", process.name, bytes(process.memory as f32));
            WidgetInfo::selected(Role::Button, true, selected, label)
        });

        let hovered = ui.rect_contains_pointer(rect);
        let back = rect.shrink2(vec2(8.0, 1.0));
        if selected {
            ui.painter().rect_filled(back, 6.0, colors.selected);
        } else if hovered {
            ui.painter().rect_filled(back, 6.0, colors.hover);
        }

        let (name, cells) = layout(rect);
        let y = rect.center().y;
        let mut x = name.left() + if row.child { 46.0 } else { 0.0 };
        if !row.child {
            if expandable {
                let hit = Rect::from_center_size(pos2(x + 5.0, y), vec2(22.0, ROW));
                let toggle = ui.interact(hit, id.with("toggle"), Sense::click());
                toggle.widget_info(|| {
                    let label = tr("Show processes", "Afficher les processus");
                    WidgetInfo::labeled(Role::DisclosureTriangle, true, label)
                });
                let ink = if toggle.hovered() {
                    colors.ink
                } else {
                    colors.ink_3
                };
                chevron(
                    ui.painter(),
                    pos2(x + 5.0, y),
                    self.open.contains(&row.item),
                    ink,
                );
                let toggled = toggle.clicked() || response.double_clicked();
                if toggled && !self.open.remove(&row.item) {
                    self.open.insert(row.item);
                }
            }
            x += 18.0;
        }
        if response.clicked() {
            self.selected = if selected { None } else { Some(row.item) };
        }
        if !row.child {
            icons.show(
                ui,
                Rect::from_center_size(pos2(x + 9.0, y), vec2(18.0, 18.0)),
                &row.group.path,
            );
            x += 27.0;
        }
        // Helpers often share one name: the PID tells them apart.
        let suffix = match row.item {
            Item::Group(_) if !expandable => String::new(),
            Item::Group(_) => row.count().to_string(),
            Item::Process(key) => key.pid.to_string(),
        };
        let ink = if row.child { colors.ink_2 } else { colors.ink };
        let room = name.right() - x - if suffix.is_empty() { 0.0 } else { 50.0 };
        x += text_in(
            ui.painter(),
            pos2(x, y),
            room,
            &process.name,
            regular(13.0),
            ink,
        );
        let p = ui.painter();
        p.text(
            pos2(x + 7.0, y),
            Align2::LEFT_CENTER,
            suffix,
            regular(12.0),
            colors.ink_3,
        );

        // Memory: bar relative to the largest app, then the number.
        let cell = cells[0];
        let track = Rect::from_min_size(pos2(cell.left() + 16.0, y - 3.0), vec2(72.0, 6.0));
        let share = process.memory as f32 / model.largest.max(1) as f32;
        p.rect_filled(track, 3.0, colors.free);
        let fill = track.with_max_x(track.left() + (track.width() * share.min(1.0)).max(2.0));
        p.rect_filled(
            fill,
            if fill.width() < 6.0 { 1.0 } else { 3.0 },
            colors.blue,
        );
        let font = if row.child {
            regular(13.0)
        } else {
            semibold(13.0)
        };
        right_text(p, cell.right(), y, &bytes(process.memory as f32), font, ink);

        // Whatever would round to nothing is a plain, quieter 0.
        let values = [
            (process.packed >= 1024).then(|| bytes(process.packed as f32)),
            (process.cpu >= 0.0005).then(|| percent(process.cpu)),
            (process.gpu >= 0.0005).then(|| percent(process.gpu)),
            (process.disk >= 1024.0).then(|| rate(process.disk)),
        ];
        for (index, (cell, value)) in cells[1..].iter().zip(values).enumerate() {
            // Not in RAM any more, so quieter than what is.
            let shown = if index == 0 { colors.ink_2 } else { colors.ink };
            let (text, ink) = value.as_deref().map_or(("0", colors.ink_3), |v| (v, shown));
            right_text(p, cell.right(), y, text, regular(13.0), ink);
        }

        if !can_close(process) {
            return None;
        }
        let mut action = None;
        response.context_menu(|ui| {
            if ui.button(tr("Quit", "Quitter")).clicked() {
                action = Some(Method::Quit);
                ui.close();
            }
            if ui.button(tr("Force quit…", "Forcer à quitter…")).clicked() {
                action = Some(Method::Force);
                ui.close();
            }
        });
        if !(hovered || selected) {
            return action;
        }
        let center = pos2(rect.right() - MARGIN - 8.0, y);
        let hit = Rect::from_center_size(center, vec2(24.0, 24.0));
        let button = ui.interact(hit, id.with("close"), Sense::click());
        button.widget_info(|| {
            let label = format!("{} {}", tr("Quit", "Quitter"), process.name);
            WidgetInfo::labeled(Role::Button, true, label)
        });
        let ink = if button.hovered() {
            ui.painter().rect_filled(hit, 6.0, colors.critical);
            egui::Color32::WHITE
        } else {
            colors.ink_2
        };
        cross(ui.painter(), center, 4.0, ink);
        if button.on_hover_text(tr("Quit", "Quitter")).clicked() {
            action = Some(Method::Quit);
        }
        action
    }
}

/// Splits a row into the name cell and one cell per column.
fn layout(rect: Rect) -> (Rect, [Rect; COLUMNS.len()]) {
    let mut right = rect.right() - MARGIN - CLOSE;
    let mut cells = [Rect::NOTHING; COLUMNS.len()];
    for (cell, (_, width)) in cells.iter_mut().zip(COLUMNS).rev() {
        *cell = rect.with_min_x(right - width).with_max_x(right);
        right -= width;
    }
    (
        rect.with_min_x(rect.left() + MARGIN).with_max_x(right),
        cells,
    )
}

fn title(column: Column) -> (&'static str, &'static str) {
    match column {
        Column::Name => (tr("Name", "Nom"), tr("Sort by name", "Trier par nom")),
        Column::Memory => (
            tr("Real memory", "Mémoire réelle"),
            tr(
                "What it holds in RAM right now, GPU memory included. This is about what closing it gives back.",
                "Ce qu’elle occupe dans la RAM maintenant, GPU compris. C’est à peu près ce que tu récupères en la fermant.",
            ),
        ),
        Column::Packed => (
            tr("Compressed", "Compressé"),
            tr(
                "Idle memory that macOS compressed or moved to the SSD, at its original size. It takes little or no RAM.",
                "Mémoire inactive que macOS a compressée ou mise sur le SSD, à sa taille d’origine. Elle prend peu ou pas de RAM.",
            ),
        ),
        Column::Cpu => (
            "CPU",
            tr(
                "Share of all cores together. 100% is the whole Mac.",
                "Part de tous les cœurs réunis. 100 % = tout le Mac.",
            ),
        ),
        Column::Gpu => ("GPU", tr("Share of GPU time.", "Part du temps GPU.")),
        Column::Disk => (
            tr("Disk", "Disque"),
            tr(
                "Read and written per second. Not disclosed for system processes.",
                "Lu et écrit par seconde. Non communiqué pour les processus système.",
            ),
        ),
    }
}
