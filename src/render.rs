use eframe::egui::{self, Color32, Stroke};
use vt100::Color;

use crate::pty::{CellStyle, StyledSpan};

pub(crate) const MIN_TERM_COLS: u16 = 2;
pub(crate) const MIN_TERM_ROWS: u16 = 2;

#[derive(Clone, Copy)]
pub(crate) struct CellMetrics {
    pub(crate) width: f32,
    pub(crate) height: f32,
}

pub(crate) fn append_span(
    job: &mut egui::text::LayoutJob,
    span: &StyledSpan,
    font_id: &egui::FontId,
    theme_fg: Color32,
    theme_bg: Color32,
) {
    let (fg, bg) = resolve_colors(span.style, theme_fg, theme_bg);
    let mut format = egui::TextFormat {
        font_id: font_id.clone(),
        color: fg,
        background: bg,
        ..Default::default()
    };

    if span.style.italic {
        format.italics = true;
    }
    if span.style.underline {
        format.underline = Stroke::new(1.0, fg);
    }

    job.append(&span.text, 0.0, format);
}

pub(crate) fn resolve_colors(
    style: CellStyle,
    theme_fg: Color32,
    theme_bg: Color32,
) -> (Color32, Color32) {
    let mut fg = resolve_vt_color(style.fg, theme_fg);
    let mut bg = resolve_vt_color(style.bg, theme_bg);

    if style.inverse {
        std::mem::swap(&mut fg, &mut bg);
    }
    if style.bold {
        fg = fg.gamma_multiply(1.18);
    }
    if style.dim {
        fg = fg.gamma_multiply(0.72);
    }

    (fg, bg)
}

fn resolve_vt_color(color: Color, fallback: Color32) -> Color32 {
    match color {
        Color::Default => fallback,
        Color::Idx(idx) => xterm_index_to_rgb(idx),
        Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

fn xterm_index_to_rgb(index: u8) -> Color32 {
    const ANSI_16: [[u8; 3]; 16] = [
        [0, 0, 0],
        [205, 49, 49],
        [13, 188, 121],
        [229, 229, 16],
        [36, 114, 200],
        [188, 63, 188],
        [17, 168, 205],
        [229, 229, 229],
        [102, 102, 102],
        [241, 76, 76],
        [35, 209, 139],
        [245, 245, 67],
        [59, 142, 234],
        [214, 112, 214],
        [41, 184, 219],
        [255, 255, 255],
    ];

    if index < 16 {
        let [r, g, b] = ANSI_16[index as usize];
        return Color32::from_rgb(r, g, b);
    }

    if (16..=231).contains(&index) {
        let color_index = index - 16;
        let r = color_index / 36;
        let g = (color_index % 36) / 6;
        let b = color_index % 6;
        let map = [0_u8, 95, 135, 175, 215, 255];
        return Color32::from_rgb(map[r as usize], map[g as usize], map[b as usize]);
    }

    let gray = 8_u8.saturating_add((index - 232).saturating_mul(10));
    Color32::from_rgb(gray, gray, gray)
}

pub(crate) fn estimate_grid_size(width: f32, height: f32, metrics: CellMetrics) -> (u16, u16) {
    let cell_width = metrics.width.max(1.0);
    let cell_height = metrics.height.max(1.0);
    let cols = (width / cell_width).floor() as u16;
    let rows = (height / cell_height).floor() as u16;
    (rows.max(MIN_TERM_ROWS), cols.max(MIN_TERM_COLS))
}

pub(crate) fn fallback_cell_metrics(font_size: f32) -> CellMetrics {
    CellMetrics {
        width: font_size * 0.60,
        height: font_size * 1.32,
    }
}

pub(crate) fn cell_metrics_from_context(ctx: &egui::Context, font_size: f32) -> CellMetrics {
    let font_id = egui::FontId::monospace(font_size);
    let (width, height) =
        ctx.fonts_mut(|fonts| (fonts.glyph_width(&font_id, 'W'), fonts.row_height(&font_id)));
    let metrics = CellMetrics { width, height };
    if metrics.width <= 0.0 || metrics.height <= 0.0 {
        fallback_cell_metrics(font_size)
    } else {
        metrics
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn plain_style() -> CellStyle {
        CellStyle {
            fg: Color::Default,
            bg: Color::Default,
            bold: false,
            dim: false,
            italic: false,
            underline: false,
            inverse: false,
        }
    }

    pub(crate) fn theme_fg() -> Color32 {
        Color32::from_rgb(200, 200, 200)
    }

    pub(crate) fn theme_bg() -> Color32 {
        Color32::from_rgb(10, 10, 10)
    }

    // ---- xterm 256-color palette ----

    #[test]
    fn xterm_ansi_16_colors_match_palette() {
        assert_eq!(xterm_index_to_rgb(0), Color32::from_rgb(0, 0, 0));
        assert_eq!(xterm_index_to_rgb(1), Color32::from_rgb(205, 49, 49));
        assert_eq!(xterm_index_to_rgb(7), Color32::from_rgb(229, 229, 229));
        assert_eq!(xterm_index_to_rgb(15), Color32::from_rgb(255, 255, 255));
    }

    #[test]
    fn xterm_color_cube_edges_are_consistent() {
        // First and last entries of the 6x6x6 cube.
        assert_eq!(xterm_index_to_rgb(16), Color32::from_rgb(0, 0, 0));
        assert_eq!(xterm_index_to_rgb(21), Color32::from_rgb(0, 0, 255));
        assert_eq!(xterm_index_to_rgb(196), Color32::from_rgb(255, 0, 0));
        assert_eq!(xterm_index_to_rgb(231), Color32::from_rgb(255, 255, 255));
    }

    #[test]
    fn xterm_gray_ramp_starts_at_8_and_steps_by_10() {
        assert_eq!(xterm_index_to_rgb(232), Color32::from_rgb(8, 8, 8));
        assert_eq!(xterm_index_to_rgb(233), Color32::from_rgb(18, 18, 18));
        assert_eq!(xterm_index_to_rgb(255), Color32::from_rgb(238, 238, 238));
    }

    // ---- color resolution ----

    #[test]
    fn resolve_vt_color_maps_each_color_variant() {
        let fallback = Color32::from_rgb(9, 9, 9);
        assert_eq!(resolve_vt_color(Color::Default, fallback), fallback);
        assert_eq!(
            resolve_vt_color(Color::Idx(1), fallback),
            Color32::from_rgb(205, 49, 49)
        );
        assert_eq!(
            resolve_vt_color(Color::Rgb(1, 2, 3), fallback),
            Color32::from_rgb(1, 2, 3)
        );
    }

    #[test]
    fn resolve_colors_default_style_uses_theme_palette() {
        let (fg, bg) = resolve_colors(plain_style(), theme_fg(), theme_bg());
        assert_eq!((fg, bg), (theme_fg(), theme_bg()));
    }

    #[test]
    fn resolve_colors_inverse_swaps_foreground_and_background() {
        let style = CellStyle {
            inverse: true,
            ..plain_style()
        };
        let (fg, bg) = resolve_colors(style, theme_fg(), theme_bg());
        assert_eq!(fg, theme_bg());
        assert_eq!(bg, theme_fg());
    }

    #[test]
    fn resolve_colors_bold_brightens_and_dim_darkens() {
        let base = CellStyle {
            fg: Color::Rgb(100, 100, 100),
            ..plain_style()
        };
        let (plain_fg, _) = resolve_colors(base, theme_fg(), theme_bg());
        assert_eq!(plain_fg, Color32::from_rgb(100, 100, 100));

        let (bold_fg, _) = resolve_colors(CellStyle { bold: true, ..base }, theme_fg(), theme_bg());
        assert_ne!(bold_fg, plain_fg, "bold should brighten the foreground");

        let (dim_fg, _) = resolve_colors(CellStyle { dim: true, ..base }, theme_fg(), theme_bg());
        assert_ne!(dim_fg, plain_fg, "dim should darken the foreground");
    }

    // ---- grid sizing ----

    #[test]
    fn estimates_grid_from_window_and_cell_metrics() {
        let metrics = fallback_cell_metrics(16.0);
        // 1280 / 9.6 = 133.3 -> 133 cols; 760 / 21.12 = 35.98 -> 35 rows.
        assert_eq!(estimate_grid_size(1280.0, 760.0, metrics), (35, 133));
    }

    #[test]
    fn grid_size_never_drops_below_minimum() {
        let metrics = fallback_cell_metrics(16.0);
        assert_eq!(
            estimate_grid_size(0.0, 0.0, metrics),
            (MIN_TERM_ROWS, MIN_TERM_COLS)
        );
        assert_eq!(
            estimate_grid_size(5.0, 5.0, metrics),
            (MIN_TERM_ROWS, MIN_TERM_COLS)
        );
    }

    #[test]
    fn degenerate_cell_metrics_are_floored_at_one_pixel() {
        let metrics = CellMetrics {
            width: 0.0,
            height: 0.0,
        };
        assert_eq!(estimate_grid_size(10.0, 20.0, metrics), (20, 10));
    }

    #[test]
    fn fallback_cell_metrics_scale_with_font_size() {
        let metrics = fallback_cell_metrics(16.0);
        assert!((metrics.width - 9.6).abs() < 0.001);
        assert!((metrics.height - 21.12).abs() < 0.001);

        let larger = fallback_cell_metrics(32.0);
        assert!((larger.width - 19.2).abs() < 0.001);
        assert!((larger.height - 42.24).abs() < 0.001);
    }
}
