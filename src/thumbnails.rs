//! Miniaturas de ventanas con ScreenCaptureKit (macOS 14+).
//!
//! Requiere el permiso de Grabación de pantalla. Las capturas se piden en segundo
//! plano y llegan al hilo principal, donde se guardan en una caché por `CGWindowID`.
//! Así, la siguiente vez que se abre el selector se ven al instante y se refrescan
//! cuando llega la captura nueva.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_app_kit::NSImage;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{
    CGImage, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess, CGWindowID,
};
use objc2_foundation::{NSError, NSSize};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};

use crate::layout;
use crate::settings::{Choice, Size};

/// Tamaño máximo de captura en píxeles: el doble del hueco en pantalla, para Retina.
fn max_pixels() -> (f64, f64) {
    let (width, height) = layout::preview(Size::load().scale());
    (2.0 * width, 2.0 * height)
}

thread_local! {
    static CACHE: RefCell<HashMap<CGWindowID, Retained<NSImage>>> = RefCell::new(HashMap::new());
}

pub fn has_permission() -> bool {
    CGPreflightScreenCaptureAccess()
}

/// Muestra el diálogo del sistema la primera vez; después solo devuelve el estado.
pub fn request_permission() -> bool {
    CGRequestScreenCaptureAccess()
}

pub fn cached(id: CGWindowID) -> Option<Retained<NSImage>> {
    CACHE.with_borrow(|cache| cache.get(&id).cloned())
}

#[cfg(feature = "selftest")]
pub fn preload(id: CGWindowID, image: Retained<NSImage>) {
    CACHE.with_borrow_mut(|cache| cache.insert(id, image));
}

/// Descarta todas las miniaturas (p. ej. si se retira el permiso de Grabación de pantalla).
pub fn clear() {
    CACHE.with_borrow_mut(|cache| cache.clear());
}

/// Descarta de la caché las ventanas que ya no existen.
pub fn retain_only(ids: &HashSet<CGWindowID>) {
    CACHE.with_borrow_mut(|cache| cache.retain(|id, _| ids.contains(id)));
}

/// Pide capturas nuevas de `ids`. `on_ready` se llama en el hilo principal por cada una.
pub fn capture(ids: HashSet<CGWindowID>, on_ready: fn(CGWindowID, &NSImage)) {
    if ids.is_empty() || !has_permission() {
        return;
    }
    let max = max_pixels();
    let handler = RcBlock::new(
        move |content: *mut SCShareableContent, _error: *mut NSError| {
            // SAFETY: ScreenCaptureKit pasa un objeto válido o nulo si hubo error.
            let Some(content) = (unsafe { content.as_ref() }) else {
                return;
            };
            // SAFETY: accesores de solo lectura sobre objetos de ScreenCaptureKit.
            for window in unsafe { content.windows() }.iter() {
                let id = unsafe { window.windowID() };
                if !ids.contains(&id) {
                    continue;
                }
                let frame = unsafe { window.frame() };
                let Some((width, height)) = fit_size(frame.size.width, frame.size.height, max)
                else {
                    continue;
                };
                capture_window(&window, id, width, height, on_ready);
            }
        },
    );
    // SAFETY: el bloque cumple la firma esperada; ScreenCaptureKit lo copia.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, false, &handler,
        );
    }
}

fn capture_window(
    window: &objc2_screen_capture_kit::SCWindow,
    id: CGWindowID,
    width: usize,
    height: usize,
    on_ready: fn(CGWindowID, &NSImage),
) {
    // SAFETY: inicializadores y setters documentados; la ventana viene del mismo contenido.
    let (filter, config) = unsafe {
        let filter =
            SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window);
        let config = SCStreamConfiguration::new();
        config.setWidth(width);
        config.setHeight(height);
        config.setShowsCursor(false);
        config.setIgnoreShadowsSingleWindow(true);
        (filter, config)
    };
    let done = RcBlock::new(move |image: *mut CGImage, _error: *mut NSError| {
        let Some(image) = NonNull::new(image) else {
            return;
        };
        // SAFETY: el puntero es un CGImage válido; lo retenemos para usarlo en otro hilo.
        let image: CFRetained<CGImage> = unsafe { CFRetained::retain(image) };
        DispatchQueue::main().exec_async(move || {
            // NSZeroSize: el tamaño en puntos sale de los píxeles; NSImageView lo escala.
            let ns_image =
                NSImage::initWithCGImage_size(NSImage::alloc(), &image, NSSize::new(0.0, 0.0));
            CACHE.with_borrow_mut(|cache| cache.insert(id, ns_image.clone()));
            on_ready(id, &ns_image);
        });
    });
    // SAFETY: filtro y configuración válidos; el bloque cumple la firma esperada.
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &filter,
            &config,
            Some(&done),
        );
    }
}

/// Escala `width`×`height` para que quepa en `max`, conservando la proporción.
/// Devuelve `None` para ventanas degeneradas.
fn fit_size(width: f64, height: f64, max: (f64, f64)) -> Option<(usize, usize)> {
    if width < 1.0 || height < 1.0 {
        return None;
    }
    let scale = (max.0 / width).min(max.1 / height);
    let w = (width * scale).round().max(1.0) as usize;
    let h = (height * scale).round().max(1.0) as usize;
    Some((w, h))
}

#[cfg(test)]
mod tests {
    use super::fit_size;

    #[test]
    fn wide_window_is_limited_by_width() {
        assert_eq!(fit_size(1920.0, 1080.0, (440.0, 280.0)), Some((440, 248)));
    }

    #[test]
    fn tall_window_is_limited_by_height() {
        assert_eq!(fit_size(600.0, 1200.0, (440.0, 280.0)), Some((140, 280)));
    }

    #[test]
    fn small_window_is_scaled_up_to_fit() {
        assert_eq!(fit_size(220.0, 140.0, (440.0, 280.0)), Some((440, 280)));
    }

    #[test]
    fn degenerate_window_is_skipped() {
        assert_eq!(fit_size(0.0, 500.0, (440.0, 280.0)), None);
    }
}
