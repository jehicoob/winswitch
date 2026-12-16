//! Activa o desactiva el Cmd+Tab nativo de macOS (selector de apps del Dock).
//!
//! Usa una API privada de SkyLight (la vía habitual en estas utilidades). Solo se
//! desactiva mientras winswitch está en ejecución y se restaura al salir, al
//! recibir SIGINT/SIGTERM o ante un panic. Si el proceso muere con SIGKILL,
//! `winswitch --restore-native` lo restaura.

use std::sync::Once;

/// IDs de los «symbolic hot keys» del sistema.
const COMMAND_TAB: i32 = 1;
const COMMAND_SHIFT_TAB: i32 = 2;

// Exportadas por SkyLight y reexportadas por CoreGraphics, que ya enlaza
// objc2-core-graphics.
unsafe extern "C" {
    fn CGSSetSymbolicHotKeyEnabled(hotkey: i32, enabled: bool) -> i32;
    fn CGSIsSymbolicHotKeyEnabled(hotkey: i32) -> bool;
}

pub fn set_enabled(enabled: bool) {
    for hotkey in [COMMAND_TAB, COMMAND_SHIFT_TAB] {
        // SAFETY: funciones C sin punteros; un ID desconocido solo devuelve error.
        let err = unsafe { CGSSetSymbolicHotKeyEnabled(hotkey, enabled) };
        if err != 0 {
            eprintln!("winswitch: CGSSetSymbolicHotKeyEnabled({hotkey}, {enabled}) devolvió {err}");
        }
    }
}

pub fn is_enabled() -> bool {
    // SAFETY: consulta de solo lectura.
    unsafe { CGSIsSymbolicHotKeyEnabled(COMMAND_TAB) }
}

/// Desactiva el atajo nativo y deja instalados (una sola vez) los mecanismos que lo restauran.
pub fn take_over() {
    static RESTORERS: Once = Once::new();
    RESTORERS.call_once(|| {
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            set_enabled(true);
            previous_hook(info);
        }));

        if let Err(err) = ctrlc::set_handler(|| {
            set_enabled(true);
            std::process::exit(0);
        }) {
            eprintln!("winswitch: no se pudo instalar el manejador de señales: {err}");
        }
    });

    set_enabled(false);
}
