//! Historial de foco por ventana (MRU, «most recently used»). Lógica pura, sin FFI.

/// Máximo de ventanas recordadas: de sobra para cualquier sesión y acota la memoria.
/// Las ventanas cerradas no se purgan: sus IDs no se reutilizan y el tope las expulsa.
const CAPACITY: usize = 512;

#[derive(Debug, Default)]
pub struct Mru {
    order: Vec<u32>,
}

impl Mru {
    /// Marca la ventana como la más reciente.
    pub fn touch(&mut self, id: u32) {
        if self.order.first() == Some(&id) {
            return;
        }
        self.order.retain(|&w| w != id);
        self.order.insert(0, id);
        self.order.truncate(CAPACITY);
    }

    /// Posición en el historial: 0 es la más reciente.
    pub fn rank(&self, id: u32) -> Option<usize> {
        self.order.iter().position(|&w| w == id)
    }
}

/// Clave de orden del selector: primero las ventanas con historial (de la más
/// reciente a la más antigua), después las visibles nunca enfocadas (por z-order)
/// y al final el resto (minimizadas u ocultas sin historial).
pub fn sort_key(mru_rank: Option<usize>, z_order: Option<usize>) -> (u8, usize) {
    match (mru_rank, z_order) {
        (Some(rank), _) => (0, rank),
        (None, Some(z)) => (1, z),
        (None, None) => (2, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_moves_window_to_front() {
        let mut mru = Mru::default();
        for id in [1, 2, 3] {
            mru.touch(id);
        }
        mru.touch(1);
        assert_eq!(mru.rank(1), Some(0));
        assert_eq!(mru.rank(3), Some(1));
        assert_eq!(mru.rank(2), Some(2));
    }

    #[test]
    fn windows_of_same_app_interleave_by_use() {
        // A1, B1, A2 enfocadas en ese orden: el selector no debe agruparlas por app.
        let (a1, b1, a2) = (10, 20, 11);
        let mut mru = Mru::default();
        for id in [a1, b1, a2] {
            mru.touch(id);
        }
        let mut ids = vec![a1, a2, b1];
        ids.sort_by_key(|&id| sort_key(mru.rank(id), None));
        assert_eq!(ids, vec![a2, b1, a1]);
    }

    #[test]
    fn capacity_is_bounded() {
        let mut mru = Mru::default();
        for id in 0..(CAPACITY as u32 + 10) {
            mru.touch(id);
        }
        assert_eq!(mru.rank(0), None);
        assert_eq!(mru.order.len(), CAPACITY);
    }

    #[test]
    fn history_beats_z_order_and_unknown_go_last() {
        let mut keys = [
            ("oculta", sort_key(None, None)),
            ("visible", sort_key(None, Some(0))),
            ("antigua", sort_key(Some(3), Some(5))),
            ("reciente", sort_key(Some(0), None)),
        ];
        keys.sort_by_key(|(_, k)| *k);
        let names: Vec<_> = keys.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, vec!["reciente", "antigua", "visible", "oculta"]);
    }
}
