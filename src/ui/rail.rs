//! Frame of the window: centered title, and the rail that lists the pages.

use super::theme::{palette, semibold};
use crate::text::tr;
use eframe::egui::{
    Color32, CursorIcon, Painter, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};

const BUTTON: f32 = 36.0;
const GAP: f32 = 8.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Processes,
    Performance,
    History,
}

/// The app's graph and its name, centered in `bar`.
pub fn title(ui: &Ui, bar: Rect) {
    let colors = palette(ui);
    let p = ui.painter();
    let text = tr(
        "iProcess · Task manager",
        "iProcess · Gestionnaire de tâches",
    );
    let galley = p.layout_no_wrap(text.to_owned(), semibold(13.0), colors.ink);
    let icon = 24.0;
    let left = bar.center().x - (galley.size().x + icon) / 2.0;
    let y = bar.center().y;
    let graph = [
        (0.0, 2.0),
        (3.5, 2.0),
        (6.5, -6.0),
        (10.0, 6.0),
        (12.5, 0.0),
        (16.0, 0.0),
    ];
    let points = graph.map(|(x, dy)| pos2(left + x, y + dy)).to_vec();
    p.line(points, Stroke::new(1.75, colors.good));
    p.galley(
        pos2(left + icon, y - galley.size().y / 2.0),
        galley,
        colors.ink,
    );
}

/// Returns the page that was clicked.
pub fn show(ui: &mut Ui, rail: Rect, current: Page) -> Option<Page> {
    let colors = palette(ui);
    let mut picked = None;
    for (index, (page, name)) in [
        (Page::Processes, tr("Processes", "Processus")),
        (Page::Performance, tr("Performance", "Performances")),
        (Page::History, tr("History", "Historique")),
    ]
    .into_iter()
    .enumerate()
    {
        let corner = pos2(
            rail.center().x - BUTTON / 2.0,
            rail.top() + 2.0 + index as f32 * (BUTTON + GAP),
        );
        let rect = Rect::from_min_size(corner, vec2(BUTTON, BUTTON));
        let active = page == current;
        let id = ui.scope_id().with(("page", index));
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(name);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, name));
        if response.clicked() {
            picked = Some(page);
        }
        let p = ui.painter();
        let mut ink = colors.ink;
        if active {
            let ring = Stroke::new(1.0, colors.amber.gamma_multiply(0.65));
            let fill = colors.amber.gamma_multiply(0.25);
            p.rect(rect, 12.0, fill, ring, StrokeKind::Inside);
        } else if response.hovered() {
            p.rect_filled(rect, 12.0, colors.raised);
        } else {
            ink = colors.ink_2;
        }
        match page {
            Page::Processes => list_glyph(p, rect.center(), ink),
            Page::Performance => chart_glyph(p, rect.center(), ink),
            Page::History => clock_glyph(p, rect.center(), ink),
        }
    }
    picked
}

/// Three lines of a list, each with its bullet.
fn list_glyph(p: &Painter, c: Pos2, ink: Color32) {
    for dy in [-5.5, 0.0, 5.5] {
        p.circle_filled(c + vec2(-7.0, dy), 1.4, ink);
        p.line_segment(
            [c + vec2(-3.0, dy), c + vec2(8.0, dy)],
            Stroke::new(1.75, ink),
        );
    }
}

/// A curve above its axes.
fn chart_glyph(p: &Painter, c: Pos2, ink: Color32) {
    let stroke = Stroke::new(1.75, ink);
    let line = |points: &[(f32, f32)]| {
        p.line(
            points.iter().map(|(x, y)| c + vec2(*x, *y)).collect(),
            stroke,
        );
    };
    line(&[(-8.0, -7.5), (-8.0, 7.5), (8.0, 7.5)]);
    line(&[(-4.0, 2.5), (-0.5, -2.0), (2.5, 1.0), (7.5, -5.5)]);
}

fn clock_glyph(p: &Painter, c: Pos2, ink: Color32) {
    let stroke = Stroke::new(1.75, ink);
    p.circle_stroke(c, 8.0, stroke);
    p.line(
        [(0.0, -4.5), (0.0, 0.5), (3.5, 2.5)]
            .map(|(x, y)| c + vec2(x, y))
            .to_vec(),
        stroke,
    );
}
