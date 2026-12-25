//! Ventanas de otros escritorios (Spaces) y de pantalla completa.
//!
//! La API pública de Accesibilidad solo devuelve las ventanas del escritorio actual. Aquí se
//! usan dos funciones privadas, cargadas con `dlsym`; si una versión de macOS las quitara,
//! winswitch sigue funcionando con las del escritorio actual:
//!
//! - `SLSCopySpacesForWindows` dice en qué escritorios está una ventana. Una app guarda
//!   ventanas cerradas que no están en ninguno: así no aparecen.
//! - `_AXUIElementCreateWithRemoteToken` da acceso a una ventana sin visitar su escritorio.

use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use objc2_application_services::AXUIElement;
use objc2_core_foundation::{CFArray, CFData, CFNumber, CFRetained};
use objc2_core_graphics::CGWindowID;

use crate::skylight;

type MainConnection = unsafe extern "C" fn() -> i32;
type CopySpacesForWindows =
    unsafe extern "C" fn(i32, i32, *const CFArray<CFNumber>) -> *mut CFArray;
type CreateWithRemoteToken = unsafe extern "C" fn(*const CFData) -> *mut AXUIElement;

/// Todos los escritorios: actuales, otros y de pantalla completa.
const ALL_SPACES: i32 = 0x7;
/// Las apps numeran sus elementos desde cero; las ventanas salen entre los primeros.
const MAX_ELEMENT: u64 = 1000;
/// Tiempo máximo buscando las ventanas de una app.
const SCAN_LIMIT: Duration = Duration::from_millis(200);

struct Api {
    connection: MainConnection,
    copy_spaces: CopySpacesForWindows,
    create_element: CreateWithRemoteToken,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: los tipos coinciden con los prototipos conocidos de estas funciones.
        unsafe {
            let connection = skylight::private_symbol(c"SLSMainConnectionID")?;
            let copy_spaces = skylight::private_symbol(c"SLSCopySpacesForWindows")?;
            let create = skylight::public_symbol(c"_AXUIElementCreateWithRemoteToken")?;
            Some(Api {
                connection: std::mem::transmute::<*mut c_void, MainConnection>(connection),
                copy_spaces: std::mem::transmute::<*mut c_void, CopySpacesForWindows>(copy_spaces),
                create_element: std::mem::transmute::<*mut c_void, CreateWithRemoteToken>(create),
            })
        }
    })
    .as_ref()
}

/// La ventana está en algún escritorio (no es una ventana cerrada que la app conserva).
pub fn is_in_a_space(id: CGWindowID) -> bool {
    let Some(api) = api() else { return false };
    let ids = CFArray::from_retained_objects(&[CFNumber::new_i64(i64::from(id))]);
    // SAFETY: función resuelta arriba; el array vive durante la llamada y el resultado
    // sigue la regla «Copy» (viene retenido).
    unsafe {
        let spaces = (api.copy_spaces)((api.connection)(), ALL_SPACES, &*ids);
        std::ptr::NonNull::new(spaces)
            .is_some_and(|spaces| !CFRetained::from_raw(spaces).is_empty())
    }
}

/// Elemento de accesibilidad de una ventana, para pasarlo entre hilos.
pub struct Found {
    pub id: CGWindowID,
    pub pid: i32,
    pub element: CFRetained<AXUIElement>,
}

// SAFETY: AXUIElement es un objeto de CoreFoundation inmutable (identifica un elemento de
// otra app) y su cuenta de referencias es atómica; se puede entregar a otro hilo.
unsafe impl Send for Found {}

/// Busca en la app `pid` las ventanas `wanted`. Es lenta (consulta a la app muchas veces):
/// solo se llama fuera del hilo principal.
pub fn find_windows(pid: i32, mut wanted: HashSet<CGWindowID>) -> Vec<Found> {
    let Some(api) = api() else { return Vec::new() };
    let limit = Instant::now() + SCAN_LIMIT;
    let mut found = Vec::new();
    for element_id in 0..MAX_ELEMENT {
        if wanted.is_empty() || Instant::now() > limit {
            break;
        }
        let token = CFData::from_bytes(&remote_token(pid, element_id));
        // SAFETY: función resuelta arriba; devuelve un elemento retenido o nulo.
        let element = unsafe {
            std::ptr::NonNull::new((api.create_element)(&*token))
                .map(|element| CFRetained::from_raw(element))
        };
        let Some(element) = element else { continue };
        if let Some(id) = crate::windows::window_id(&element)
            && wanted.contains(&id)
            && crate::windows::is_user_window(&element)
        {
            wanted.remove(&id);
            found.push(Found { id, pid, element });
        }
    }
    found
}

/// Identificador de un elemento de otra app: pid, cero, la marca «coco» y su número.
fn remote_token(pid: i32, element: u64) -> [u8; 20] {
    let mut token = [0; 20];
    token[0..4].copy_from_slice(&pid.to_ne_bytes());
    token[8..12].copy_from_slice(&0x636f_636f_u32.to_ne_bytes());
    token[12..20].copy_from_slice(&element.to_ne_bytes());
    token
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_token_layout() {
        let token = remote_token(0x0102_0304, 7);
        assert_eq!(token[0..4], 0x0102_0304_i32.to_ne_bytes());
        assert_eq!(token[4..8], [0; 4]);
        assert_eq!(token[12..20], 7_u64.to_ne_bytes());
    }

    #[test]
    fn unknown_window_is_in_no_space() {
        assert!(!is_in_a_space(CGWindowID::MAX));
    }
}
