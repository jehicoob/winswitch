//! Textos de la interfaz en español e inglés, uno al lado del otro: al añadir uno, el
//! compilador obliga a escribir los dos.

use std::sync::OnceLock;

use objc2_foundation::NSBundle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    /// Idioma para un código de macOS (`es-419`, `en-GB`…). Lo que no es español usa inglés.
    fn from_code(code: &str) -> Self {
        let language = code.split(['-', '_']).next().unwrap_or_default();
        if language.eq_ignore_ascii_case("es") {
            Lang::Es
        } else {
            Lang::En
        }
    }
}

/// Idioma de esta sesión: lo elige macOS entre los de `Info.plist` según tus idiomas o el
/// que fijes en Ajustes.
pub fn lang() -> Lang {
    static LANG: OnceLock<Lang> = OnceLock::new();
    *LANG.get_or_init(|| {
        let preferred = NSBundle::mainBundle().preferredLocalizations();
        let code = preferred.firstObject().map(|code| code.to_string());
        Lang::from_code(&code.unwrap_or_default())
    })
}

macro_rules! strings {
    ($($name:ident: $es:literal, $en:literal;)*) => {
        $(pub fn $name() -> &'static str {
            match lang() {
                Lang::Es => $es,
                Lang::En => $en,
            }
        })*
    };
}

strings! {
    // Estado
    starting: "Iniciando…", "Starting…";
    active: "Activo: Cmd+Tab cambia de ventana", "Active: Cmd+Tab switches windows";
    missing_permission: "Falta el permiso de Accesibilidad", "Accessibility permission needed";
    permission_lost: "Falta el permiso de Accesibilidad: Cmd+Tab nativo restaurado",
        "Accessibility permission needed: the macOS Cmd+Tab is back";
    keyboard_error: "Error: no se pudo interceptar el teclado", "Error: could not intercept the keyboard";

    // Menú
    settings: "Ajustes…", "Settings…";
    open_at_login: "Abrir al iniciar sesión", "Open at login";
    enable_previews: "Activar previsualizaciones (Grabación de pantalla)…",
        "Enable previews (Screen Recording)…";
    enable_previews_hint: "Tras conceder el permiso, macOS pide salir y volver a abrir winswitch.",
        "After you grant the permission, macOS asks you to quit and reopen winswitch.";
    quit: "Salir y restaurar Cmd+Tab", "Quit and restore Cmd+Tab";

    // Ajustes
    settings_title: "Ajustes de winswitch", "winswitch Settings";
    language: "Idioma:", "Language:";
    language_system: "El del sistema", "System default";
    language_note: "Se aplica al volver a abrir winswitch.", "Takes effect the next time you open winswitch.";
    appearance: "Panel:", "Panel:";
    appearance_dark: "Oscuro", "Dark";
    appearance_light: "Claro", "Light";
    appearance_system: "Igual que el sistema", "Same as system";
    thumbnails: "Miniaturas:", "Thumbnails:";
    size_small: "Pequeñas", "Small";
    size_medium: "Medianas", "Medium";
    size_large: "Grandes", "Large";
    windows: "Mostrar ventanas:", "Show windows:";
    all_spaces: "De todos los escritorios", "From all desktops";
    active_screen: "Solo de la pantalla donde está el puntero", "Only on the screen with the pointer";
    excluded: "Apps excluidas:", "Excluded apps:";
    exclude_app: "Excluir una app abierta…", "Exclude an open app…";
    include_again: "Quitar", "Remove";
    none_excluded: "Ninguna", "None";
    startup: "Inicio:", "Startup:";

    // Línea de comandos
    usage: "Uso: winswitch [--version | --restore-native | --disable-login-item]",
        "Usage: winswitch [--version | --restore-native | --disable-login-item]";
    unknown_option: "Opción desconocida:", "Unknown option:";
    native_restored: "Cmd+Tab nativo restaurado.", "The macOS Cmd+Tab is back.";
    native_not_restored: "macOS no ha restaurado su Cmd+Tab. Cierra la sesión y vuelve a entrar.",
        "macOS did not restore its Cmd+Tab. Log out and back in.";
}

#[cfg(test)]
mod tests {
    use super::Lang;

    #[test]
    fn spanish_variants_use_spanish_and_the_rest_english() {
        for code in ["es", "es-419", "es_ES"] {
            assert_eq!(Lang::from_code(code), Lang::Es, "{code}");
        }
        for code in ["en", "en-GB", "fr", "est", ""] {
            assert_eq!(Lang::from_code(code), Lang::En, "{code}");
        }
    }
}
