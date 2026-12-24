//! App icons, loaded once each.

use super::theme::palette;
use crate::sys::apps;
use eframe::egui::{Color32, ColorImage, Rect, TextureHandle, TextureOptions, Ui, pos2};
use std::collections::HashMap;

/// Pixels per side: sharp at 2x for the 32-point icon in the side panel.
const SIZE: usize = 64;

#[derive(Default)]
pub struct Icons {
    textures: HashMap<String, Option<TextureHandle>>,
}

impl Icons {
    pub fn show(&mut self, ui: &Ui, rect: Rect, path: &str) {
        let texture = match self.textures.get(path) {
            Some(known) => known,
            None => {
                let texture = load(ui, path);
                self.textures.entry(path.to_owned()).or_insert(texture)
            }
        };
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        match texture {
            Some(texture) => {
                ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
            }
            None => {
                // Command-line tools have no icon of their own.
                let colors = palette(ui);
                let tile = rect.shrink(rect.width() * 0.12);
                ui.painter()
                    .rect_filled(tile, rect.width() * 0.2, colors.free);
                let line = tile.shrink(tile.width() * 0.28);
                let stroke = eframe::egui::Stroke::new(1.25, colors.ink_3);
                ui.painter().line(
                    vec![line.left_top(), line.center(), line.left_bottom()],
                    stroke,
                );
            }
        }
    }
}

fn load(ui: &Ui, path: &str) -> Option<TextureHandle> {
    if !path.ends_with(".app") {
        return None;
    }
    let pixels = apps::icon(path, SIZE)?;
    let image = ColorImage::from_rgba_premultiplied([SIZE, SIZE], &pixels);
    let options =
        TextureOptions::LINEAR.with_mipmap_mode(Some(eframe::egui::TextureFilter::Linear));
    Some(ui.ctx().load_texture(path, image, options))
}
