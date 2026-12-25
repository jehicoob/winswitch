//! Enumeración y enfoque de ventanas.
//!
//! - El orden (z-order, de delante hacia atrás) sale de CoreGraphics.
//! - Las ventanas «reales» (estándar o diálogo), su título y su estado salen de
//!   la API de accesibilidad, que no necesita permiso de grabación de pantalla.
//! - Se cruzan con `_AXUIElementGetWindow`, una API privada estable que usan
//!   las utilidades de gestión de ventanas para obtener el `CGWindowID` de un `AXUIElement`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;

use crate::{focus_tracker, mru, settings, skylight, spaces};
use dispatch2::{DispatchQoS, DispatchQueue, DispatchRetained, GlobalQueueIdentifier};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSImage, NSRunningApplication,
    NSWorkspace,
};
use objc2_application_services::{AXError, AXUIElement};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGRect,
};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowID, CGWindowListCopyWindowInfo,
    CGWindowListOption, kCGWindowBounds, kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID,
    kCGWindowSharingState,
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

/// Una ventana vista antes: permite mostrarla cuando la API de accesibilidad no la da
/// (está en otro escritorio o su app no responde).
struct Known {
    pid: i32,
    title: String,
    element: CFRetained<AXUIElement>,
}

thread_local! {
    static KNOWN: RefCell<HashMap<CGWindowID, Known>> = RefCell::new(HashMap::new());
    /// Ventanas ya buscadas en otros escritorios sin éxito: no se repite la búsqueda.
    static SEARCHED: RefCell<HashSet<CGWindowID>> = RefCell::new(HashSet::new());
}

/// Lista las ventanas de las apps normales, de la más reciente a la más antigua según el
/// historial de foco; las nunca enfocadas van después. `screen` limita la lista a las de
/// una pantalla (en coordenadas de CoreGraphics).
pub fn list(screen: Option<CGRect>) -> Vec<WindowInfo> {
    // La ventana enfocada ahora mismo es siempre la más reciente.
    focus_tracker::touch_frontmost();
    let snapshot = Snapshot::take();
    let excluded = settings::excluded_apps();
    let all_spaces = settings::all_spaces();
    KNOWN.with_borrow_mut(|known| known.retain(|id, _| snapshot.windows.contains_key(id)));

    let mut windows = Vec::new();
    for app in regular_apps() {
        if app
            .bundleIdentifier()
            .is_some_and(|id| excluded.contains(&id.to_string()))
        {
            continue;
        }
        let pid = app.processIdentifier();
        let current = ax_windows(pid);
        let responds = current.is_some();
        let mut entries: Vec<WindowInfo> = current
            .unwrap_or_default()
            .into_iter()
            .map(|(element, id)| WindowInfo {
                id,
                pid,
                app_name: String::new(),
                title: ax_string(&element, "AXTitle").unwrap_or_default(),
                minimized: ax_bool(&element, "AXMinimized").unwrap_or(false),
                icon: None,
                element,
            })
            .collect();
        remember(&entries);
        let listed: HashSet<CGWindowID> = entries.iter().map(|w| w.id).collect();
        // Las que faltan: de otros escritorios o, si la app no responde, todas.
        entries.extend(KNOWN.with_borrow(|known| {
            known
                .iter()
                .filter(|(id, window)| window.pid == pid && !listed.contains(id))
                .filter(|(id, _)| {
                    let here = snapshot.z_order.contains_key(id);
                    (here && !responds) || (!here && all_spaces && spaces::is_in_a_space(**id))
                })
                .map(|(id, window)| WindowInfo {
                    id: *id,
                    pid,
                    app_name: String::new(),
                    title: responds
                        .then(|| ax_string(&window.element, "AXTitle"))
                        .flatten()
                        .unwrap_or_else(|| window.title.clone()),
                    minimized: false,
                    icon: None,
                    element: window.element.clone(),
                })
                .collect::<Vec<_>>()
        }));
        let name = app
            .localizedName()
            .map(|name| name.to_string())
            .unwrap_or_default();
        let icon = app.icon();
        for window in &mut entries {
            window.app_name.clone_from(&name);
            window.icon.clone_from(&icon);
        }
        windows.extend(entries);
    }
    if let Some(screen) = screen {
        windows.retain(|w| {
            let bounds = snapshot.windows.get(&w.id).map(|seen| seen.bounds);
            bounds.is_none_or(|bounds| has_center(screen, bounds))
        });
    }
    if all_spaces {
        search_other_spaces(&snapshot);
    }

    windows.sort_by_key(|w| {
        mru::sort_key(
            focus_tracker::rank(w.id),
            snapshot.z_order.get(&w.id).copied(),
        )
    });
    windows
}

fn remember(windows: &[WindowInfo]) {
    KNOWN.with_borrow_mut(|known| {
        for window in windows {
            known.insert(
                window.id,
                Known {
                    pid: window.pid,
                    title: window.title.clone(),
                    element: window.element.clone(),
                },
            );
        }
    });
}

/// Aprende las ventanas que aún no conocemos, de este y de otros escritorios. Se llama al
/// arrancar y al cambiar de escritorio. Consulta a las apps en segundo plano: el hilo
/// principal atiende el teclado y una app colgada no debe retrasarlo.
pub fn discover() {
    if !settings::all_spaces() {
        return;
    }
    let pids: Vec<i32> = regular_apps()
        .iter()
        .map(|app| app.processIdentifier())
        .collect();
    background_queue().exec_async(move || {
        let found = pids
            .into_iter()
            .flat_map(|pid| {
                let windows = ax_windows(pid).unwrap_or_default().into_iter();
                windows.map(move |(element, id)| spaces::Found { id, pid, element })
            })
            .map(with_title)
            .collect();
        DispatchQueue::main().exec_async(move || {
            learn(found);
            search_other_spaces(&Snapshot::take());
        });
    });
}

fn background_queue() -> DispatchRetained<DispatchQueue> {
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
        DispatchQoS::Utility,
    ))
}

fn with_title(window: spaces::Found) -> (spaces::Found, String) {
    let title = ax_string(&window.element, "AXTitle").unwrap_or_default();
    (window, title)
}

/// Recuerda las ventanas nuevas; de las conocidas se queda lo que ya había.
fn learn(found: Vec<(spaces::Found, String)>) {
    KNOWN.with_borrow_mut(|known| {
        for (window, title) in found {
            known.entry(window.id).or_insert(Known {
                pid: window.pid,
                title,
                element: window.element,
            });
        }
    });
}

/// Busca en segundo plano las de otros escritorios, para que ya estén la próxima vez que
/// abras el selector.
fn search_other_spaces(snapshot: &Snapshot) {
    let regular: HashSet<i32> = regular_apps()
        .iter()
        .map(|app| app.processIdentifier())
        .collect();
    let mut wanted: HashMap<i32, HashSet<CGWindowID>> = HashMap::new();
    KNOWN.with_borrow(|known| {
        SEARCHED.with_borrow_mut(|searched| {
            searched.retain(|id| snapshot.windows.contains_key(id));
            for (id, window) in &snapshot.windows {
                if regular.contains(&window.pid)
                    && !snapshot.z_order.contains_key(id)
                    && !known.contains_key(id)
                    && window.bounds.size.width >= MIN_SIDE
                    && window.bounds.size.height >= MIN_SIDE
                    && !searched.contains(id)
                    && spaces::is_in_a_space(*id)
                {
                    searched.insert(*id);
                    wanted.entry(window.pid).or_default().insert(*id);
                }
            }
        });
    });
    if wanted.is_empty() {
        return;
    }
    background_queue().exec_async(move || {
        for (pid, ids) in wanted {
            let found = spaces::find_windows(pid, ids)
                .into_iter()
                .map(with_title)
                .collect();
            DispatchQueue::main().exec_async(move || learn(found));
        }
    });
}

/// Menos que esto no es una ventana en la que se trabaje.
const MIN_SIDE: f64 = 50.0;

/// El centro de `window` cae dentro de `screen`.
fn has_center(screen: CGRect, window: CGRect) -> bool {
    let x = window.origin.x + window.size.width / 2.0;
    let y = window.origin.y + window.size.height / 2.0;
    (screen.origin.x..screen.origin.x + screen.size.width).contains(&x)
        && (screen.origin.y..screen.origin.y + screen.size.height).contains(&y)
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

struct Seen {
    pid: i32,
    bounds: CGRect,
}

/// Las ventanas normales (capa 0) que existen ahora mismo, según CoreGraphics.
struct Snapshot {
    windows: HashMap<CGWindowID, Seen>,
    /// Posición de delante hacia atrás de las visibles en los escritorios actuales.
    z_order: HashMap<CGWindowID, usize>,
}

impl Snapshot {
    fn take() -> Self {
        let mut z_order = HashMap::new();
        let visible =
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
        for (id, _) in normal_windows(visible) {
            let next = z_order.len();
            z_order.entry(id).or_insert(next);
        }
        let windows = normal_windows(CGWindowListOption::OptionAll)
            .into_iter()
            .collect();
        Self { windows, z_order }
    }
}

/// Ventanas visibles, de delante hacia atrás.
pub fn visible_ids() -> Vec<CGWindowID> {
    let option =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    normal_windows(option)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

fn normal_windows(option: CGWindowListOption) -> Vec<(CGWindowID, Seen)> {
    let Some(list) = CGWindowListCopyWindowInfo(option, 0) else {
        return Vec::new();
    };
    // SAFETY: CGWindowListCopyWindowInfo devuelve un CFArray de CFDictionary<CFString, CFType>.
    let list: &CFArray<CFDictionary<CFString, CFType>> = unsafe { list.cast_unchecked() };
    // SAFETY: las claves son CFString estáticas del sistema.
    let (k_layer, k_number, k_pid) =
        unsafe { (kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID) };
    list.iter()
        .filter(|info| dict_i64(info, k_layer) == Some(0))
        .filter_map(|info| {
            let id = CGWindowID::try_from(dict_i64(&info, k_number)?).ok()?;
            let pid = i32::try_from(dict_i64(&info, k_pid)?).ok()?;
            let bounds = dict_bounds(&info).unwrap_or_default();
            Some((id, Seen { pid, bounds }))
        })
        .collect()
}

/// Ventanas AX de una app que son ventanas de usuario, con su `CGWindowID`. `None` si la
/// app no responde a tiempo.
fn ax_windows(pid: i32) -> Option<Vec<(CFRetained<AXUIElement>, CGWindowID)>> {
    // SAFETY: ver `focus`.
    let app = unsafe { AXUIElement::new_application(pid) };
    let array = ax_attr(&app, "AXWindows")?.downcast::<CFArray>().ok()?;
    // SAFETY: el atributo AXWindows es un CFArray de AXUIElement.
    let array: &CFArray<AXUIElement> = unsafe { array.cast_unchecked() };

    let windows = array
        .iter()
        .filter(|w| is_user_window(w))
        .filter_map(|w| window_id(&w).map(|id| (w, id)))
        .collect();
    Some(windows)
}

/// Ventana estándar o diálogo; no paletas, menús ni otros elementos.
pub fn is_user_window(element: &AXUIElement) -> bool {
    matches!(
        ax_string(element, "AXSubrole").as_deref(),
        Some("AXStandardWindow" | "AXDialog")
    )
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

fn dict_bounds(dict: &CFDictionary<CFString, CFType>) -> Option<CGRect> {
    // SAFETY: clave estática del sistema.
    let bounds = dict.get(unsafe { kCGWindowBounds })?;
    let bounds = bounds.downcast::<CFDictionary>().ok()?;
    let mut rect = CGRect::default();
    // SAFETY: `rect` es un puntero válido; el diccionario es el que documenta CoreGraphics.
    let ok = unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect) };
    ok.then_some(rect)
}

#[cfg(feature = "selftest")]
impl WindowInfo {
    /// Ventana inventada para dibujar el panel sin permisos.
    pub fn sample(
        id: CGWindowID,
        title: &str,
        minimized: bool,
        icon: Option<Retained<NSImage>>,
    ) -> Self {
        let pid = std::process::id() as i32;
        Self {
            id,
            pid,
            app_name: "App".to_owned(),
            title: title.to_owned(),
            minimized,
            icon,
            // SAFETY: ver `focus`.
            element: unsafe { AXUIElement::new_application(pid) },
        }
    }
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::{CGPoint, CGSize};

    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
    }

    #[test]
    fn a_window_belongs_to_the_screen_with_its_center() {
        let (left, right) = (
            rect(0.0, 0.0, 1000.0, 800.0),
            rect(1000.0, 0.0, 1000.0, 800.0),
        );
        let mostly_right = rect(900.0, 100.0, 600.0, 400.0);
        assert!(!has_center(left, mostly_right));
        assert!(has_center(right, mostly_right));
    }
}
