//! Colors and fonts. Chart colors were checked for color-blind separation.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, Theme,
};
use egui::epaint::text::{FontTweak, VariationCoords};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub surface: Color32,
    pub raised: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub ink: Color32,
    pub ink_2: Color32,
    pub ink_3: Color32,
    /// Apps. Also every single-series chart.
    pub blue: Color32,
    /// System.
    pub orange: Color32,
    /// Compressed.
    pub aqua: Color32,
    /// Reclaimable cache: neutral, because it is not a cost.
    pub cache: Color32,
    pub free: Color32,
    pub good: Color32,
    pub warning: Color32,
    pub critical: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const LIGHT: Palette = Palette {
    surface: hex(0xffffff),
    raised: hex(0xf5f5f4),
    line: hex(0xe6e6e4),
    hover: hex(0xf3f3f2),
    selected: hex(0xe3eefb),
    ink: hex(0x191919),
    ink_2: hex(0x5c5c5c),
    ink_3: hex(0x767676),
    blue: hex(0x257de0),
    orange: hex(0xf47230),
    aqua: hex(0x00b894),
    cache: hex(0xc4c4c1),
    free: hex(0xebebe9),
    good: hex(0x0aac23),
    warning: hex(0xfbb315),
    critical: hex(0xdc3c3d),
};

const DARK: Palette = Palette {
    surface: hex(0x191919),
    raised: hex(0x232323),
    line: hex(0x303030),
    hover: hex(0x222222),
    selected: hex(0x1d3450),
    ink: hex(0xefefef),
    ink_2: hex(0xb0b0b0),
    ink_3: hex(0x8f8f8f),
    blue: hex(0x338ced),
    orange: hex(0xe76624),
    aqua: hex(0x00a888),
    cache: hex(0x5e5e5e),
    free: hex(0x2e2e2e),
    good: hex(0x0aac23),
    warning: hex(0xfbb315),
    critical: hex(0xdc3c3d),
};

pub fn palette(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    for (theme, colors) in [(Theme::Light, LIGHT), (Theme::Dark, DARK)] {
        ctx.style_mut_of(theme, |style| {
            for font in style.text_styles.values_mut() {
                font.family = FontFamily::Proportional;
                font.size = 13.0;
            }
            style.spacing.button_padding = egui::vec2(12.0, 5.0);
            style.interaction.selectable_labels = false;
            style.interaction.tooltip_delay = 0.25;
            let v = &mut style.visuals;
            v.panel_fill = colors.surface;
            v.window_fill = colors.surface;
            v.window_stroke = Stroke::new(1.0, colors.line);
            v.window_corner_radius = CornerRadius::same(12);
            v.menu_corner_radius = CornerRadius::same(8);
            v.extreme_bg_color = colors.raised;
            v.selection.bg_fill = colors.selected;
            v.selection.stroke = Stroke::new(1.0, colors.blue);
            let widgets = &mut v.widgets;
            for (state, fill) in [
                (&mut widgets.noninteractive, colors.surface),
                (&mut widgets.inactive, colors.raised),
                (&mut widgets.hovered, colors.line),
                (&mut widgets.active, colors.line),
                (&mut widgets.open, colors.line),
            ] {
                state.bg_fill = fill;
                state.weak_bg_fill = fill;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke = Stroke::new(1.0, colors.ink);
                state.corner_radius = CornerRadius::same(7);
                state.expansion = 0.0;
            }
            // Checkbox background: must stand out from the window.
            widgets.inactive.bg_fill = colors.cache;
            widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.line);
        });
    }
}

/// Uses the Mac's own San Francisco, so nothing has to be bundled.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let mut fallback = Vec::new();
    if let Some(unicode) = map_file(c"/System/Library/Fonts/Supplemental/Arial Unicode.ttf") {
        fonts
            .font_data
            .insert("unicode".into(), Arc::new(FontData::from_static(unicode)));
        fallback.push("unicode".to_owned());
    }
    let system = map_file(c"/System/Library/Fonts/SFNS.ttf")
        .or_else(|| map_file(c"/System/Library/Fonts/Helvetica.ttc"))
        .expect("macOS always ships its system font");
    for (name, weight, family) in [
        ("regular", 400.0, FontFamily::Proportional),
        ("semibold", 600.0, FontFamily::Name("semibold".into())),
    ] {
        let tweak = FontTweak {
            coords: VariationCoords::new([(b"wght", weight)]),
            ..Default::default()
        };
        fonts.font_data.insert(
            name.into(),
            Arc::new(FontData::from_static(system).tweak(tweak)),
        );
        let mut chain = vec![name.to_owned()];
        chain.extend(fallback.iter().cloned());
        if family == FontFamily::Proportional {
            fonts.families.insert(FontFamily::Monospace, chain.clone());
        }
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}

/// Maps a file for the life of the app. Its pages stay file-backed, so macOS
/// can drop them at will instead of charging them to us.
fn map_file(path: &std::ffi::CStr) -> Option<&'static [u8]> {
    unsafe {
        let file = libc::open(path.as_ptr(), libc::O_RDONLY);
        if file < 0 {
            return None;
        }
        let mut stat: libc::stat = std::mem::zeroed();
        let size = if libc::fstat(file, &mut stat) == 0 {
            stat.st_size as usize
        } else {
            0
        };
        let data = if size == 0 {
            libc::MAP_FAILED
        } else {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                file,
                0,
            )
        };
        libc::close(file);
        (data != libc::MAP_FAILED)
            .then(|| std::slice::from_raw_parts(data.cast_const().cast(), size))
    }
}
