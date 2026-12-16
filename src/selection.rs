//! Selección circular dentro de la lista de ventanas. Lógica pura, sin FFI.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    len: usize,
    index: usize,
}

impl Selection {
    /// Selección inicial al abrir el selector, igual que Alt+Tab en Windows:
    /// hacia delante empieza en la ventana anterior (índice 1); hacia atrás, en la última.
    pub fn open(len: usize, backwards: bool) -> Option<Self> {
        if len == 0 {
            return None;
        }
        let index = if backwards {
            len - 1
        } else if len > 1 {
            1
        } else {
            0
        };
        Some(Self { len, index })
    }

    pub fn index(&self) -> usize {
        self.index
    }

    /// Selecciona directamente un elemento (ratón); ignora índices fuera de rango.
    pub fn set(&mut self, index: usize) {
        if index < self.len {
            self.index = index;
        }
    }

    pub fn next(&mut self) {
        self.index = (self.index + 1) % self.len;
    }

    pub fn prev(&mut self) {
        self.index = (self.index + self.len - 1) % self.len;
    }

    /// Mueve la selección a la misma columna de la fila contigua (flechas arriba/abajo).
    pub fn move_rows(&mut self, columns: usize, down: bool) {
        if columns == 0 {
            return;
        }
        let target = if down {
            self.index + columns
        } else {
            self.index.wrapping_sub(columns)
        };
        if target < self.len {
            self.index = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_selects_valid_index_only() {
        let mut sel = Selection::open(3, false).unwrap();
        sel.set(2);
        assert_eq!(sel.index(), 2);
        sel.set(7);
        assert_eq!(sel.index(), 2);
    }

    #[test]
    fn empty_list_has_no_selection() {
        assert_eq!(Selection::open(0, false), None);
    }

    #[test]
    fn forward_open_selects_previous_window() {
        assert_eq!(Selection::open(3, false).unwrap().index(), 1);
    }

    #[test]
    fn single_window_selects_itself() {
        assert_eq!(Selection::open(1, false).unwrap().index(), 0);
    }

    #[test]
    fn backward_open_selects_last_window() {
        assert_eq!(Selection::open(4, true).unwrap().index(), 3);
    }

    #[test]
    fn next_and_prev_wrap_around() {
        let mut sel = Selection::open(3, true).unwrap();
        sel.next();
        assert_eq!(sel.index(), 0);
        sel.prev();
        assert_eq!(sel.index(), 2);
    }

    #[test]
    fn move_rows_stays_inside_bounds() {
        let mut sel = Selection::open(7, false).unwrap(); // índice 1, 4 columnas
        sel.move_rows(4, true);
        assert_eq!(sel.index(), 5);
        sel.move_rows(4, true); // 9 no existe: no se mueve
        assert_eq!(sel.index(), 5);
        sel.move_rows(4, false);
        assert_eq!(sel.index(), 1);
        sel.move_rows(4, false); // fila -1 no existe
        assert_eq!(sel.index(), 1);
    }
}
