//! Enumeración y enfoque de ventanas.
//!
//! - El orden (z-order, de delante hacia atrás) sale de CoreGraphics.
//! - Las ventanas «reales» (estándar o diálogo), su título y su estado salen de
//!   la API de accesibilidad, que no necesita permiso de grabación de pantalla.
//! - Se cruzan con `_AXUIElementGetWindow`, una API privada estable que usan
//!   las utilidades de gestión de ventanas para obtener el `CGWindowID` de un `AXUIElement`.

use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;

use crate::{focus_tracker, mru, skylight};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSImage, NSRunningApplication,
    NSWorkspace,
};
use objc2_application_services::{AXError, AXUIElement};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use objc2_core_graphics::{
    CGWindowID, CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowLayer, kCGWindowNumber,
    kCGWindowOwnerPID, kCGWindowSharingState,
};

/// Tiempo máximo por llamada de accesibilidad: una app colgada no debe congelar el selector.
const AX_TIMEOUT_SECS: f32 = 0.25;

unsafe extern "C" {
    fn _AXUIElementGetWindow(element: &AXUIElement, out: *mut CGWindowID) -> AXError;
}

pub struct WindowInfo {
    pub id: CGWindowID,
    pub pid: i32,
    pub app_name: String,
    pub title: String,
    pub minimized: bool,
    pub icon: Option<Retained<NSImage>>,
    element: CFRetained<AXUIElement>,
}

impl WindowInfo {
    /// Texto a mostrar: el título de la ventana o, si no tiene, el nombre de la app.
    pub fn label(&self) -> &str {
        if self.title.trim().is_empty() {
            &self.app_name
        } else {
            &self.title
        }
    }
}

pub fn init_ax_timeout() {
    // SAFETY: el elemento de sistema siempre existe; el timeout se aplica a todo el proceso.
    unsafe {
        AXUIElement::new_system_wide().set_messaging_timeout(AX_TIMEOUT_SECS);
    }
}

/// Apps normales (con ventanas y Dock) en ejecución, sin contar winswitch.
pub fn regular_apps() -> Vec<Retained<NSRunningApplication>> {
    let own_pid = std::process::id() as i32;
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            app.activationPolicy() == NSApplicationActivationPolicy::Regular
                && app.processIdentifier() != own_pid
        })
        .collect()
}

/// Lista las ventanas de las apps normales del Space actual, de la más reciente
/// a la más antigua según el historial de foco; las nunca enfocadas van después.
pub fn list() -> Vec<WindowInfo> {
    // La ventana enfocada ahora mismo es siempre la más reciente.
    focus_tracker::touch_frontmost();
    let z_order = onscreen_z_order();

    let mut windows = Vec::new();
    for app in regular_apps() {
        let pid = app.processIdentifier();
        let app_name = app
            .localizedName()
            .map(|n| n.to_string())
            .unwrap_or_default();
        let icon = app.icon();
        for (element, id) in ax_windows(pid) {
            windows.push(WindowInfo {
                id,
                pid,
                app_name: app_name.clone(),
                title: ax_string(&element, "AXTitle").unwrap_or_default(),
                minimized: ax_bool(&element, "AXMinimized").unwrap_or(false),
                icon: icon.clone(),
                element,
            });
        }
    }

    windows.sort_by_key(|w| mru::sort_key(focus_tracker::rank(w.id), z_order.get(&w.id).copied()));
    windows
}

/// Trae al frente la ventana indicada y activa su app.
pub fn focus(window: &WindowInfo) {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(window.pid);
    if let Some(app) = &app
        && app.isHidden()
    {
        app.unhide();
    }
    if window.minimized {
        ax_set_bool(&window.element, "AXMinimized", false);
    }
    focus_tracker::touch(window.id);
    // Vía preferida: traer al frente SOLO esta ventana (no todas las de la app).
    if skylight::focus_window(window.pid, window.id) {
        raise(&window.element);
        return;
    }
    // Alternativa pública: activa la app entera (puede subir todas sus ventanas).
    raise(&window.element);
    ax_set_bool(&window.element, "AXMain", true);
    // SAFETY: `new_application` acepta cualquier pid; si no existe, las llamadas fallan sin más.
    let ax_app = unsafe { AXUIElement::new_application(window.pid) };
    ax_set_bool(&ax_app, "AXFrontmost", true);
    if let Some(app) = app {
        #[allow(deprecated)]
        app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
    }
}

fn raise(element: &AXUIElement) {
    // SAFETY: el elemento es una ventana AX válida obtenida de su app.
    unsafe {
        element.perform_action(&CFString::from_static_str("AXRaise"));
    }
}

/// `CGWindowID` de una ventana AX (API privada estable `_AXUIElementGetWindow`).
pub fn window_id(element: &AXUIElement) -> Option<CGWindowID> {
    let mut id: CGWindowID = 0;
    // SAFETY: `id` es un puntero válido a CGWindowID.
    let err = unsafe { _AXUIElementGetWindow(element, &mut id) };
    (err == AXError::Success && id != 0).then_some(id)
}

/// Ventana con el foco dentro de la app `pid`, si la hay.
pub fn focused_window_id(pid: i32) -> Option<CGWindowID> {
    // SAFETY: ver `focus`.
    let app = unsafe { AXUIElement::new_application(pid) };
    let window = ax_attr(&app, "AXFocusedWindow")?
        .downcast::<AXUIElement>()
        .ok()?;
    window_id(&window)
}

/// Ventanas cuyas apps piden no ser capturadas (`NSWindowSharingNone`, p. ej. gestores de
/// contraseñas): nunca se les hace miniatura.
pub fn unshareable_ids() -> HashSet<CGWindowID> {
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionAll, 0) else {
        return HashSet::new();
    };
    // SAFETY: CGWindowListCopyWindowInfo devuelve un CFArray de CFDictionary<CFString, CFType>.
    let list: &CFArray<CFDictionary<CFString, CFType>> = unsafe { list.cast_unchecked() };
    // SAFETY: las claves son CFString estáticas del sistema.
    let (k_sharing, k_number) = unsafe { (kCGWindowSharingState, kCGWindowNumber) };
    list.iter()
        .filter(|info| dict_i64(info, k_sharing) == Some(SHARING_NONE))
        .filter_map(|info| dict_i64(&info, k_number).map(|id| id as CGWindowID))
        .collect()
}

/// `kCGWindowSharingNone`.
const SHARING_NONE: i64 = 0;

/// `CGWindowID` → posición en el z-order de las ventanas visibles (capa 0).
fn onscreen_z_order() -> HashMap<CGWindowID, usize> {
    let option =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(option, 0) else {
        return HashMap::new();
    };
    // SAFETY: CGWindowListCopyWindowInfo devuelve un CFArray de CFDictionary<CFString, CFType>.
    let list: &CFArray<CFDictionary<CFString, CFType>> = unsafe { list.cast_unchecked() };
    // SAFETY: las claves son CFString estáticas del sistema.
    let (k_layer, k_number, k_pid) =
        unsafe { (kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID) };

    let mut order = HashMap::new();
    for info in list.iter() {
        if dict_i64(&info, k_layer) != Some(0) || dict_i64(&info, k_pid).is_none() {
            continue;
        }
        if let Some(id) = dict_i64(&info, k_number) {
            let next = order.len();
            order.entry(id as CGWindowID).or_insert(next);
        }
    }
    order
}

/// Ventanas AX de una app que son ventanas de usuario, con su `CGWindowID`.
fn ax_windows(pid: i32) -> Vec<(CFRetained<AXUIElement>, CGWindowID)> {
    // SAFETY: ver `focus`.
    let app = unsafe { AXUIElement::new_application(pid) };
    let Some(value) = ax_attr(&app, "AXWindows") else {
        return Vec::new();
    };
    let Ok(array) = value.downcast::<CFArray>() else {
        return Vec::new();
    };
    // SAFETY: el atributo AXWindows es un CFArray de AXUIElement.
    let array: &CFArray<AXUIElement> = unsafe { array.cast_unchecked() };

    array
        .iter()
        .filter(|w| {
            matches!(
                ax_string(w, "AXSubrole").as_deref(),
                Some("AXStandardWindow" | "AXDialog")
            )
        })
        .filter_map(|w| window_id(&w).map(|id| (w, id)))
        .collect()
}

fn ax_attr(element: &AXUIElement, name: &'static str) -> Option<CFRetained<CFType>> {
    let attribute = CFString::from_static_str(name);
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` es un puntero válido; si la llamada tiene éxito recibimos +1 retain.
    let err = unsafe { element.copy_attribute_value(&attribute, NonNull::from(&mut value)) };
    if err != AXError::Success {
        return None;
    }
    // SAFETY: regla «Copy»: el valor devuelto ya viene retenido.
    NonNull::new(value.cast_mut()).map(|ptr| unsafe { CFRetained::from_raw(ptr) })
}

fn ax_string(element: &AXUIElement, name: &'static str) -> Option<String> {
    ax_attr(element, name)?
        .downcast::<CFString>()
        .ok()
        .map(|s| s.to_string())
}

fn ax_bool(element: &AXUIElement, name: &'static str) -> Option<bool> {
    ax_attr(element, name)?
        .downcast::<CFBoolean>()
        .ok()
        .map(|b| b.as_bool())
}

fn ax_set_bool(element: &AXUIElement, name: &'static str, value: bool) {
    let attribute = CFString::from_static_str(name);
    // SAFETY: atributos booleanos documentados de AX; un fallo solo devuelve AXError.
    unsafe {
        element.set_attribute_value(&attribute, CFBoolean::new(value));
    }
}

fn dict_i64(dict: &CFDictionary<CFString, CFType>, key: &CFString) -> Option<i64> {
    dict.get(key)?.downcast::<CFNumber>().ok()?.as_i64()
}
