//! Medidas del panel: tamaño de cada elemento, columnas, filas y desplazamiento. Lógica
//! pura, sin FFI.

pub const HEADER_H: f64 = 28.0;
pub const INSET: f64 = 8.0;
pub const GAP: f64 = 8.0;
pub const PAD: f64 = 16.0;
const PREVIEW_W: f64 = 220.0;
const PREVIEW_H: f64 = 138.0;
/// Parte de la pantalla que puede ocupar el panel.
const MAX_WIDTH: f64 = 0.9;
const MAX_HEIGHT: f64 = 0.86;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub item_w: f64,
    pub item_h: f64,
    pub columns: usize,
    /// Tamaño de la rejilla entera.
    pub content: (f64, f64),
    /// Tamaño del panel; más bajo que la rejilla si no cabe en la pantalla.
    pub panel: (f64, f64),
}

impl Layout {
    pub fn new(count: usize, scale: f64, screen: (f64, f64)) -> Self {
        let (preview_w, preview_h) = preview(scale);
        let item_w = preview_w + 2.0 * INSET;
        let item_h = preview_h + HEADER_H + INSET + 4.0;
        let fits = ((screen.0 * MAX_WIDTH - 2.0 * PAD + GAP) / (item_w + GAP)).floor();
        let columns = (fits.max(1.0) as usize).min(count.max(1));
        let rows = count.div_ceil(columns).max(1);
        let span = |n: usize, size: f64| 2.0 * PAD + n as f64 * (size + GAP) - GAP;
        let content = (span(columns, item_w), span(rows, item_h));
        Self {
            item_w,
            item_h,
            columns,
            content,
            panel: (content.0, content.1.min((screen.1 * MAX_HEIGHT).floor())),
        }
    }

    pub fn scrolls(&self) -> bool {
        self.panel.1 < self.content.1
    }

    /// Esquina inferior izquierda del elemento, con el origen abajo (como AppKit).
    pub fn origin(&self, index: usize) -> (f64, f64) {
        let (col, row) = (index % self.columns, index / self.columns);
        (
            PAD + col as f64 * (self.item_w + GAP),
            self.content.1 - PAD - self.item_h - row as f64 * (self.item_h + GAP),
        )
    }

    /// Desplazamiento más cercano a `current` con el elemento entero a la vista.
    pub fn scroll_to(&self, index: usize, current: f64) -> f64 {
        let bottom = self.origin(index).1 - PAD;
        let top = bottom + self.item_h + 2.0 * PAD;
        let max = self.content.1 - self.panel.1;
        current.max(top - self.panel.1).min(bottom).clamp(0.0, max)
    }
}

/// Hueco de la miniatura, en puntos.
pub fn preview(scale: f64) -> (f64, f64) {
    ((PREVIEW_W * scale).round(), (PREVIEW_H * scale).round())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f64, f64) = (1440.0, 900.0);

    #[test]
    fn few_windows_fit_without_scrolling() {
        let layout = Layout::new(5, 1.0, SCREEN);
        assert_eq!((layout.item_w, layout.item_h), (236.0, 178.0));
        assert_eq!(layout.columns, 5);
        assert!(!layout.scrolls());
        assert_eq!(layout.origin(0), (16.0, 16.0));
    }

    #[test]
    fn panel_never_exceeds_the_screen() {
        for count in [1, 7, 40, 200] {
            for scale in [0.75, 1.0, 1.4] {
                let layout = Layout::new(count, scale, SCREEN);
                assert!(layout.panel.0 <= SCREEN.0 && layout.panel.1 <= SCREEN.1);
            }
        }
    }

    #[test]
    fn every_window_can_be_scrolled_into_view() {
        let layout = Layout::new(60, 1.0, SCREEN);
        assert!(layout.scrolls());
        let mut offset = layout.content.1 - layout.panel.1;
        for index in (0..60).chain((0..60).rev()) {
            offset = layout.scroll_to(index, offset);
            let y = layout.origin(index).1;
            assert!(
                y >= offset && y + layout.item_h <= offset + layout.panel.1,
                "{index}"
            );
        }
    }

    #[test]
    fn scrolling_stays_put_when_the_window_is_already_visible() {
        let layout = Layout::new(60, 1.0, SCREEN);
        let top = layout.content.1 - layout.panel.1;
        assert_eq!(layout.scroll_to(0, top), top);
        assert_eq!(layout.scroll_to(1, top), top);
    }

    #[test]
    fn a_tiny_screen_still_shows_one_column() {
        assert_eq!(Layout::new(3, 1.4, (200.0, 200.0)).columns, 1);
    }
}
