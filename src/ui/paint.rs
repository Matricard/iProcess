//! Small drawing helpers shared by the views.

use super::theme::Palette;
use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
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

/// Area with its baseline, and a crosshair on hover.
pub fn curve(ui: &mut Ui, rect: Rect, colors: &Palette, curve: &Curve) -> Response {
    let response = ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter();
    let count = curve.series.len();
    p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, colors.line));
    area(p, rect, curve);
    if let Some(pointer) = response.hover_pos()
        && count > 0
    {
        let back = ((rect.right() - pointer.x) / curve.step(rect)).round() as usize;
        let index = (count - 1).saturating_sub(back);
        let point = curve.at(rect, index);
        p.vline(point.x, rect.y_range(), Stroke::new(1.0, colors.ink_3));
        p.circle(point, 4.0, curve.color, Stroke::new(2.0, colors.surface));
        let ago = (count - 1 - index) * crate::model::INTERVAL;
        let when = if ago == 0 {
            crate::text::tr("now", "maintenant").to_owned()
        } else if ago < 60 {
            format!("−{ago} s")
        } else {
            format!("−{} min {:02} s", ago / 60, ago % 60)
        };
        let label = format!("{}  ·  {when}", (curve.format)(curve.series[index]));
        response.clone().on_hover_ui_at_pointer(|ui| {
            ui.label(label);
        });
    }
    response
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
