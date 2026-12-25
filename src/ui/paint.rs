//! Small drawing helpers shared by the views.

use super::theme::{Palette, regular, semibold};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2, Rect, Response, Role,
    Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo,
    epaint::text::{LayoutJob, TextWrapping},
    pos2, vec2,
};
use std::collections::VecDeque;

/// Draws one line of text, shortened with "…" beyond `width`. Returns its width.
pub fn text_in(p: &Painter, at: Pos2, width: f32, text: &str, font: FontId, ink: Color32) -> f32 {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    let galley = p.layout_job(job);
    let size = galley.size();
    p.galley(at - vec2(0.0, size.y / 2.0), galley, ink);
    size.x
}

pub fn chevron(p: &Painter, center: Pos2, open: bool, ink: Color32) {
    let points = if open {
        [vec2(-3.5, -1.75), vec2(0.0, 1.75), vec2(3.5, -1.75)]
    } else {
        [vec2(-1.75, -3.5), vec2(1.75, 0.0), vec2(-1.75, 3.5)]
    };
    p.line(points.map(|v| center + v).to_vec(), Stroke::new(1.5, ink));
}

pub fn cross(p: &Painter, center: Pos2, radius: f32, ink: Color32) {
    let stroke = Stroke::new(1.5, ink);
    for (a, b) in [
        (vec2(-1.0, -1.0), vec2(1.0, 1.0)),
        (vec2(-1.0, 1.0), vec2(1.0, -1.0)),
    ] {
        p.line_segment([center + a * radius, center + b * radius], stroke);
    }
}

pub struct Curve<'a> {
    pub series: &'a VecDeque<f32>,
    /// Number of samples across the full width.
    pub span: usize,
    pub max: f32,
    pub color: Color32,
    pub format: fn(f32) -> String,
}

impl Curve<'_> {
    fn step(&self, rect: Rect) -> f32 {
        rect.width() / (self.span - 1) as f32
    }

    /// Newest value at the right edge.
    pub fn at(&self, rect: Rect, index: usize) -> Pos2 {
        let back = (self.series.len() - 1 - index) as f32;
        let share = (self.series[index] / self.max.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
        pos2(
            rect.right() - back * self.step(rect),
            rect.bottom() - 1.0 - share * (rect.height() - 3.0),
        )
    }

    pub fn points(&self, rect: Rect) -> Vec<Pos2> {
        (0..self.series.len()).map(|i| self.at(rect, i)).collect()
    }
}

/// Line over a light wash of the same color.
pub fn area(p: &Painter, rect: Rect, curve: &Curve) {
    let points = curve.points(rect);
    if points.len() < 2 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let wash = curve.color.gamma_multiply(0.18);
    for point in &points {
        mesh.colored_vertex(*point, wash);
        mesh.colored_vertex(pos2(point.x, rect.bottom()), wash);
    }
    for i in 0..points.len() as u32 - 1 {
        mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
        mesh.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
    }
    p.add(Shape::mesh(mesh));
    p.line(points, Stroke::new(1.75, curve.color));
}

/// Name, value, color and explanation of one part of a whole.
pub type Part<'a> = (&'a str, u64, Color32, &'a str);

/// A bar split between the parts of a whole, above their names and values.
pub fn breakdown(
    ui: &mut Ui,
    rect: Rect,
    parts: &[Part],
    format: fn(u64) -> String,
    colors: &Palette,
) {
    let bar = Rect::from_min_size(rect.left_top(), vec2(rect.width(), 18.0));
    let whole = parts.iter().map(|part| part.1).sum::<u64>().max(1);
    let gap = 2.0;
    let space = bar.width() - gap * (parts.len() - 1) as f32;
    let column = rect.width() / parts.len() as f32;
    let mut x = bar.left();
    for (index, (name, value, color, about)) in parts.iter().enumerate() {
        let width = space * (*value as f64 / whole as f64) as f32;
        let segment = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
        let mut corners = CornerRadius::ZERO;
        if index == 0 {
            (corners.nw, corners.sw) = (4, 4);
        }
        if index == parts.len() - 1 {
            (corners.ne, corners.se) = (4, 4);
        }
        let value = format(*value);
        let tip = format!("{name} : {value}\n{about}");
        let spot = pos2(rect.left() + column * index as f32, bar.bottom() + 12.0);
        let swatch = Rect::from_min_size(spot + vec2(0.0, 3.0), vec2(9.0, 9.0));
        let p = ui.painter();
        p.rect_filled(segment, corners, *color);
        p.rect_filled(swatch, 2.0, *color);
        if *color == colors.free {
            // Too close to the background to be seen without an outline.
            let line = Stroke::new(1.0, colors.ink_3);
            p.rect_stroke(swatch, 2.0, line, StrokeKind::Inside);
        }
        let text = |y: f32, text: &str, font, ink| {
            let at = spot + vec2(14.0, y);
            p.text(at, Align2::LEFT_TOP, text, font, ink);
        };
        text(0.0, name, regular(12.0), colors.ink_2);
        text(15.0, &value, semibold(13.0), colors.ink);

        let legend = Rect::from_min_size(spot, vec2(column - 4.0, 34.0));
        for (kind, area) in [("segment", segment), ("legend", legend)] {
            let id = ui.scope_id().with((kind, index));
            ui.interact(area, id, Sense::hover()).on_hover_text(&tip);
        }
        x += width + gap;
    }
}

/// One choice among a few, side by side. Returns the one that was clicked.
pub fn segments(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    names: &[&str],
    active: Option<usize>,
    colors: &Palette,
) -> Option<usize> {
    ui.painter().rect_filled(rect, 9.0, colors.raised);
    let size = vec2(
        (rect.width() - 6.0) / names.len() as f32,
        rect.height() - 6.0,
    );
    let mut clicked = None;
    for (index, name) in names.iter().enumerate() {
        let left = rect.left() + 3.0 + index as f32 * size.x;
        let tab = Rect::from_min_size(pos2(left, rect.top() + 3.0), size);
        let active = active == Some(index);
        let response = ui
            .interact(tab, ui.scope_id().with((id, index)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, *name));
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
            clicked = Some(index);
        }
    }
    clicked
}

/// Text button with an optional emphasis color.
pub fn button(ui: &mut Ui, label: &str, danger: Option<Color32>) -> Response {
    let mut text = egui::RichText::new(label);
    let mut widget = egui::Button::new(text.clone());
    if let Some(color) = danger {
        text = text.color(Color32::WHITE);
        widget = egui::Button::new(text).fill(color);
    }
    ui.add(widget)
}

pub fn right_text(p: &Painter, right: f32, y: f32, text: &str, font: FontId, ink: Color32) -> f32 {
    p.text(pos2(right, y), Align2::RIGHT_CENTER, text, font, ink)
        .width()
}
