//! Settings page, and the file that keeps the choices.

use super::paint::segments;
use super::rail::Page;
use super::theme::{Palette, palette, regular, semibold};
use crate::model::INTERVAL;
use crate::storage;
use crate::text::tr;
use eframe::egui::{
    Align2, Color32, CursorIcon, Rect, Role, Sense, Stroke, ThemePreference, Ui, WidgetInfo, pos2,
    vec2,
};
use std::io;

const MARGIN: f32 = 20.0;
const ROW: f32 = 64.0;
const SEGMENT: f32 = 100.0;
const FILE: &str = "settings.txt";

const THEMES: [(&str, ThemePreference); 3] = [
    ("auto", ThemePreference::System),
    ("light", ThemePreference::Light),
    ("dark", ThemePreference::Dark),
];
const STARTS: [(&str, Page); 3] = [
    ("processes", Page::Processes),
    ("performance", Page::Performance),
    ("history", Page::History),
];
/// Seconds between two readings.
const INTERVALS: [(&str, usize); 3] = [("2", INTERVAL), ("5", 5), ("10", 10)];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub theme: ThemePreference,
    /// Page shown when iProcess opens.
    pub start: Page,
    pub interval: usize,
    pub on_top: bool,
    /// Asks before quitting an app too.
    pub confirm: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            start: Page::Processes,
            interval: INTERVAL,
            on_top: false,
            confirm: false,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::parse(&storage::read(storage::file(FILE).as_deref()))
    }

    pub fn save(&self) -> io::Result<()> {
        storage::file(FILE).map_or(Ok(()), |file| storage::write(&file, &self.format()))
    }

    fn format(&self) -> String {
        format!(
            "theme={}\nstart={}\ninterval={}\non_top={}\nconfirm={}\n",
            word(&THEMES, self.theme),
            word(&STARTS, self.start),
            word(&INTERVALS, self.interval),
            self.on_top,
            self.confirm
        )
    }

    /// Whatever is missing or not understood keeps its default.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "theme" => set(&mut settings.theme, &THEMES, value),
                "start" => set(&mut settings.start, &STARTS, value),
                "interval" => set(&mut settings.interval, &INTERVALS, value),
                "on_top" => settings.on_top = value == "true",
                "confirm" => settings.confirm = value == "true",
                _ => {}
            }
        }
        settings
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let colors = palette(ui);
        let area = ui.max_rect().shrink2(vec2(MARGIN, 18.0));
        ui.painter().text(
            area.left_top(),
            Align2::LEFT_TOP,
            tr("Settings", "Paramètres"),
            semibold(22.0),
            colors.ink,
        );
        let row = |index: usize| {
            let top = area.top() + 44.0 + index as f32 * ROW;
            Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), ROW))
        };
        choice(
            ui,
            row(0),
            tr("Appearance", "Apparence"),
            tr(
                "Auto follows the setting of your Mac.",
                "Auto suit le réglage de ton Mac.",
            ),
            [
                tr("Auto", "Auto"),
                tr("Light", "Clair"),
                tr("Dark", "Sombre"),
            ],
            &THEMES,
            &mut self.theme,
            &colors,
        );
        choice(
            ui,
            row(1),
            tr("First page", "Page de départ"),
            tr(
                "The one shown when iProcess opens.",
                "Celle qui s’affiche à l’ouverture d’iProcess.",
            ),
            [
                tr("Processes", "Processus"),
                tr("Performance", "Performances"),
                tr("History", "Historique"),
            ],
            &STARTS,
            &mut self.start,
            &colors,
        );
        choice(
            ui,
            row(2),
            tr("Refresh", "Mise à jour"),
            tr(
                "Slower uses less power, and Performance goes further back.",
                "Plus lent consomme moins, et Performances remonte plus loin.",
            ),
            [
                tr("Every 2 s", "2 secondes"),
                tr("Every 5 s", "5 secondes"),
                tr("Every 10 s", "10 secondes"),
            ],
            &INTERVALS,
            &mut self.interval,
            &colors,
        );
        switch(
            ui,
            row(3),
            tr("Always on top", "Toujours au premier plan"),
            tr(
                "The window stays above the other apps.",
                "La fenêtre reste au-dessus des autres apps.",
            ),
            &mut self.on_top,
            &colors,
        );
        switch(
            ui,
            row(4),
            tr(
                "Ask before quitting an app",
                "Demander avant de quitter une app",
            ),
            tr(
                "Force quitting always asks.",
                "Forcer à quitter demande toujours.",
            ),
            &mut self.confirm,
            &colors,
        );
        ui.painter().text(
            area.left_bottom(),
            Align2::LEFT_BOTTOM,
            concat!("iProcess ", env!("CARGO_PKG_VERSION")),
            regular(12.0),
            colors.ink_3,
        );
    }
}

fn word<T: PartialEq>(choices: &[(&'static str, T)], value: T) -> &'static str {
    let found = choices.iter().find(|(_, v)| *v == value);
    found.map_or("", |(word, _)| word)
}

fn set<T: Copy>(target: &mut T, choices: &[(&str, T)], word: &str) {
    if let Some((_, value)) = choices.iter().find(|(w, _)| *w == word) {
        *target = *value;
    }
}

fn describe(ui: &Ui, row: Rect, title: &str, about: &str, colors: &Palette) {
    let p = ui.painter();
    let line = Stroke::new(1.0, colors.line);
    p.hline(row.x_range(), row.bottom(), line);
    let at = row.left_center();
    let (up, down) = (vec2(0.0, -9.0), vec2(0.0, 10.0));
    p.text(
        at + up,
        Align2::LEFT_CENTER,
        title,
        semibold(13.0),
        colors.ink,
    );
    p.text(
        at + down,
        Align2::LEFT_CENTER,
        about,
        regular(12.0),
        colors.ink_2,
    );
}

#[allow(clippy::too_many_arguments)]
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    row: Rect,
    title: &str,
    about: &str,
    names: [&str; 3],
    choices: &[(&str, T); 3],
    value: &mut T,
    colors: &Palette,
) {
    describe(ui, row, title, about, colors);
    let size = vec2(3.0 * SEGMENT, 30.0);
    let rect = Rect::from_min_size(row.right_center() - vec2(size.x, size.y / 2.0), size);
    let active = choices.iter().position(|(_, v)| v == value);
    if let Some(index) = segments(ui, rect, title, &names, active, colors) {
        *value = choices[index].1;
    }
}

fn switch(ui: &mut Ui, row: Rect, title: &str, about: &str, on: &mut bool, colors: &Palette) {
    describe(ui, row, title, about, colors);
    let size = vec2(40.0, 24.0);
    let rect = Rect::from_min_size(row.right_center() - vec2(size.x, size.y / 2.0), size);
    let response = ui
        .interact(row, ui.scope_id().with(title), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *on = !*on;
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, title));
    let slide = ui.animate_bool(response.id, *on);
    let radius = size.y / 2.0;
    let fill = if *on { colors.good } else { colors.cache };
    let knob = pos2(
        rect.left() + radius + slide * (size.x - size.y),
        rect.center().y,
    );
    let p = ui.painter();
    p.rect_filled(rect, radius, fill);
    p.circle_filled(knob, radius - 3.0, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let settings = Settings {
            theme: ThemePreference::Light,
            start: Page::History,
            interval: 5,
            on_top: true,
            confirm: true,
        };
        assert_eq!(Settings::parse(&settings.format()), settings);
        let odd = "interval=0\ntheme=pink\nnonsense\nstart=\n";
        assert_eq!(Settings::parse(odd), Settings::default());
    }
}
