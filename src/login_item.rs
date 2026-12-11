//! Arranque al iniciar sesión con `SMAppService` (macOS 13+).
//! Solo funciona con la app empaquetada; lo normal es tenerla en /Applications.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

fn service() -> objc2::rc::Retained<SMAppService> {
    // SAFETY: llamada de clase sin argumentos.
    unsafe { SMAppService::mainAppService() }
}

pub fn is_enabled() -> bool {
    // SAFETY: consulta de solo lectura.
    let status = unsafe { service().status() };
    status == SMAppServiceStatus::Enabled || status == SMAppServiceStatus::RequiresApproval
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let service = service();
    // SAFETY: métodos de instancia documentados; los errores llegan como NSError.
    let result = unsafe {
        if enabled {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    result.map_err(|err| err.localizedDescription().to_string())?;

    // macOS puede exigir que el usuario lo apruebe en Ajustes › General › Ítems de inicio.
    // SAFETY: ver arriba.
    if enabled && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval {
        unsafe { SMAppService::openSystemSettingsLoginItems() };
    }
    Ok(())
}
