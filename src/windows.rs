//! Enumeración y enfoque de ventanas.
//!
//! - El orden (z-order, de delante hacia atrás) sale de CoreGraphics.
//! - Las ventanas «reales» (estándar o diálogo), su título y su estado salen de
//!   la API de accesibilidad, que no necesita permiso de grabación de pantalla.
//! - Se cruzan con `_AXUIElementGetWindow`, una API privada estable que usan
//!   AltTab, yabai y similares para obtener el `CGWindowID` de un `AXUIElement`.

use std::collections::HashMap;
use std::ptr::NonNull;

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
    kCGWindowOwnerPID,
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

/// Lista las ventanas de las apps normales del Space actual, de la más reciente
/// a la más antigua. Las minimizadas y las de apps ocultas van al final.
pub fn list() -> Vec<WindowInfo> {
    let z_order = onscreen_z_order();
    let own_pid = std::process::id() as i32;

    let workspace = NSWorkspace::sharedWorkspace();
    let mut windows = Vec::new();
    for app in workspace.runningApplications().iter() {
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
            continue;
        }
        let pid = app.processIdentifier();
        if pid == own_pid {
            continue;
        }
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

    // Orden estable: primero las visibles por z-order; después el resto, tal cual.
    windows.sort_by_key(|w| z_order.get(&w.id).copied().unwrap_or(usize::MAX));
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
    // SAFETY: el elemento es una ventana AX válida obtenida de su app.
    unsafe {
        window
            .element
            .perform_action(&CFString::from_static_str("AXRaise"));
    }
    ax_set_bool(&window.element, "AXMain", true);
    // SAFETY: `new_application` acepta cualquier pid; si no existe, las llamadas fallan sin más.
    let ax_app = unsafe { AXUIElement::new_application(window.pid) };
    ax_set_bool(&ax_app, "AXFrontmost", true);
    if let Some(app) = app {
        #[allow(deprecated)]
        app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
    }
}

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
        .filter_map(|w| {
            let mut id: CGWindowID = 0;
            // SAFETY: `id` es un puntero válido a CGWindowID.
            let err = unsafe { _AXUIElementGetWindow(&w, &mut id) };
            (err == AXError::Success && id != 0).then_some((w, id))
        })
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
