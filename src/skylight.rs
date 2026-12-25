//! Enfoque de UNA ventana concreta con APIs privadas de SkyLight (técnica habitual en las
//! utilidades de gestión de ventanas para macOS).
//!
//! Activar una app con las APIs públicas (o con `AXFrontmost`) sube todas sus
//! ventanas a la vez, y eso deja el orden agrupado por app. Estas funciones traen al
//! frente solo la ventana pedida. Se cargan con `dlsym`: si una versión de macOS las
//! quitara, `focus_window` devuelve `false` y se usa el método público.

use std::ffi::{CStr, c_void};
use std::sync::OnceLock;

#[repr(C)]
#[derive(Default)]
struct ProcessSerialNumber {
    high: u32,
    low: u32,
}

type GetProcessForPid = unsafe extern "C" fn(i32, *mut ProcessSerialNumber) -> i32;
type SetFrontProcessWithOptions = unsafe extern "C" fn(*const ProcessSerialNumber, u32, u32) -> i32;
type PostEventRecordTo = unsafe extern "C" fn(*const ProcessSerialNumber, *const u8) -> i32;

/// `kCPSUserGenerated`: el cambio de foco cuenta como acción del usuario.
const CPS_USER_GENERATED: u32 = 0x200;

struct Api {
    get_process_for_pid: GetProcessForPid,
    set_front_process: SetFrontProcessWithOptions,
    post_event_record: PostEventRecordTo,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: los tipos coinciden con los prototipos conocidos de estas funciones.
        unsafe {
            let get_process_for_pid = public_symbol(c"GetProcessForPID")?;
            let set_front_process = private_symbol(c"_SLPSSetFrontProcessWithOptions")?;
            let post_event_record = private_symbol(c"SLPSPostEventRecordTo")?;
            Some(Api {
                get_process_for_pid: std::mem::transmute::<*mut c_void, GetProcessForPid>(
                    get_process_for_pid,
                ),
                set_front_process: std::mem::transmute::<*mut c_void, SetFrontProcessWithOptions>(
                    set_front_process,
                ),
                post_event_record: std::mem::transmute::<*mut c_void, PostEventRecordTo>(
                    post_event_record,
                ),
            })
        }
    })
    .as_ref()
}

/// Función de SkyLight, o `None` si esta versión de macOS no la tiene.
pub fn private_symbol(name: &CStr) -> Option<*mut c_void> {
    let path = c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight";
    // SAFETY: ruta C válida; el framework se queda cargado mientras viva la app.
    let skylight = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY) };
    if skylight.is_null() {
        return None;
    }
    // SAFETY: `skylight` viene de dlopen.
    unsafe { symbol(skylight, name) }
}

/// Función de los frameworks que ya enlaza winswitch.
pub fn public_symbol(name: &CStr) -> Option<*mut c_void> {
    // SAFETY: RTLD_DEFAULT busca en lo ya cargado.
    unsafe { symbol(libc::RTLD_DEFAULT, name) }
}

unsafe fn symbol(handle: *mut c_void, name: &CStr) -> Option<*mut c_void> {
    // SAFETY: `handle` viene de dlopen o es RTLD_DEFAULT; `name` es una cadena C.
    let ptr = unsafe { libc::dlsym(handle, name.as_ptr()) };
    (!ptr.is_null()).then_some(ptr)
}

/// Trae al frente solo la ventana `window_id` de `pid` y la hace ventana clave.
pub fn focus_window(pid: i32, window_id: u32) -> bool {
    let Some(api) = api() else {
        return false;
    };
    let mut psn = ProcessSerialNumber::default();
    // SAFETY: punteros válidos a estructuras locales; funciones resueltas arriba.
    unsafe {
        if (api.get_process_for_pid)(pid, &mut psn) != 0 {
            return false;
        }
        if (api.set_front_process)(&psn, window_id, CPS_USER_GENERATED) != 0 {
            return false;
        }
        // Dos eventos sintéticos «make key window» (formato conocido de SkyLight).
        for kind in [0x01u8, 0x02] {
            let record = key_window_record(kind, window_id);
            (api.post_event_record)(&psn, record.as_ptr());
        }
    }
    true
}

fn key_window_record(kind: u8, window_id: u32) -> [u8; 0xf8] {
    let mut bytes = [0u8; 0xf8];
    bytes[0x04] = 0xf8;
    bytes[0x08] = kind;
    bytes[0x3a] = 0x10;
    bytes[0x20..0x30].fill(0xff);
    bytes[0x3c..0x40].copy_from_slice(&window_id.to_ne_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::key_window_record;

    #[test]
    fn key_window_record_layout() {
        let record = key_window_record(0x02, 0x1234_5678);
        assert_eq!(record[0x04], 0xf8);
        assert_eq!(record[0x08], 0x02);
        assert_eq!(record[0x3a], 0x10);
        assert!(record[0x20..0x30].iter().all(|&b| b == 0xff));
        assert_eq!(&record[0x3c..0x40], &0x1234_5678u32.to_ne_bytes());
    }
}
