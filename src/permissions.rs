//! Comprobación del permiso de Accesibilidad (TCC).

use objc2_application_services::{AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};

/// Devuelve si el proceso tiene permiso de Accesibilidad. Con `prompt`, macOS
/// muestra el diálogo que lleva a Ajustes del Sistema la primera vez.
pub fn accessibility_trusted(prompt: bool) -> bool {
    // SAFETY: la constante es un CFString estático del sistema.
    let key: &CFString = unsafe { kAXTrustedCheckOptionPrompt };
    let options = CFDictionary::from_slices(&[key], &[CFBoolean::new(prompt)]);
    // SAFETY: el diccionario tiene claves CFString y valores CFBoolean, como exige la API.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) }
}
