//! Ajustes guardados con las preferencias estándar de macOS.

use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSString, NSUserDefaults};

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn string(key: &str) -> Option<String> {
    defaults()
        .stringForKey(&NSString::from_str(key))
        .map(|value| value.to_string())
}

fn set_string(key: &str, value: &str) {
    // SAFETY: NSString es un valor admitido por NSUserDefaults.
    unsafe {
        defaults().setObject_forKey(Some(&NSString::from_str(value)), &NSString::from_str(key))
    };
}

/// Opción con nombre estable en las preferencias; la primera es la de fábrica.
pub trait Choice: Copy + PartialEq + 'static {
    const KEY: &'static str;
    const ALL: &'static [(Self, &'static str)];

    fn load() -> Self {
        let saved = string(Self::KEY);
        Self::ALL
            .iter()
            .find(|(_, name)| saved.as_deref() == Some(name))
            .map_or(Self::ALL[0].0, |(value, _)| *value)
    }

    fn save(self) {
        if let Some((_, name)) = Self::ALL.iter().find(|(value, _)| *value == self) {
            set_string(Self::KEY, name);
        }
    }
}

/// Apariencia del panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
    System,
}

impl Choice for Theme {
    const KEY: &'static str = "theme";
    const ALL: &'static [(Self, &'static str)] = &[
        (Theme::Dark, "dark"),
        (Theme::Light, "light"),
        (Theme::System, "system"),
    ];
}

/// Tamaño de las miniaturas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Medium,
    Small,
    Large,
}

impl Size {
    pub fn scale(self) -> f64 {
        match self {
            Size::Small => 0.75,
            Size::Medium => 1.0,
            Size::Large => 1.4,
        }
    }
}

impl Choice for Size {
    const KEY: &'static str = "thumbnailSize";
    const ALL: &'static [(Self, &'static str)] = &[
        (Size::Medium, "medium"),
        (Size::Small, "small"),
        (Size::Large, "large"),
    ];
}

const CURRENT_SPACE_ONLY: &str = "currentSpaceOnly";

/// Mostrar también las ventanas de otros escritorios (por defecto, sí).
pub fn all_spaces() -> bool {
    !defaults().boolForKey(&NSString::from_str(CURRENT_SPACE_ONLY))
}

pub fn set_all_spaces(on: bool) {
    defaults().setBool_forKey(!on, &NSString::from_str(CURRENT_SPACE_ONLY));
}

const ACTIVE_SCREEN_ONLY: &str = "activeScreenOnly";

/// Mostrar solo las ventanas de la pantalla donde está el puntero (por defecto, no).
pub fn active_screen_only() -> bool {
    defaults().boolForKey(&NSString::from_str(ACTIVE_SCREEN_ONLY))
}

pub fn set_active_screen_only(on: bool) {
    defaults().setBool_forKey(on, &NSString::from_str(ACTIVE_SCREEN_ONLY));
}

const EXCLUDED: &str = "excludedApps";

/// Identificadores (`com.ejemplo.app`) de las apps que no aparecen en el selector.
pub fn excluded_apps() -> Vec<String> {
    defaults()
        .stringArrayForKey(&NSString::from_str(EXCLUDED))
        .map(|list| list.iter().map(|id| id.to_string()).collect())
        .unwrap_or_default()
}

pub fn set_excluded_apps(ids: &[String]) {
    let ids: Vec<_> = ids.iter().map(|id| NSString::from_str(id)).collect();
    let list = NSArray::from_retained_slice(&ids);
    // SAFETY: un NSArray de NSString es un valor admitido por NSUserDefaults.
    unsafe { defaults().setObject_forKey(Some(&list), &NSString::from_str(EXCLUDED)) };
}

const LANGUAGE: &str = "language";
/// Clave estándar de macOS: idiomas preferidos, aquí solo para winswitch.
const APPLE_LANGUAGES: &str = "AppleLanguages";

/// Idioma elegido (`es`, `en`) o `None` para seguir al sistema.
pub fn language() -> Option<String> {
    string(LANGUAGE)
}

/// Vale desde el próximo arranque: macOS elige el idioma de una app al abrirla.
pub fn set_language(code: Option<&str>) {
    let system = NSString::from_str(APPLE_LANGUAGES);
    let Some(code) = code else {
        defaults().removeObjectForKey(&NSString::from_str(LANGUAGE));
        defaults().removeObjectForKey(&system);
        return;
    };
    set_string(LANGUAGE, code);
    let list = NSArray::from_retained_slice(&[NSString::from_str(code)]);
    // SAFETY: ver `set_excluded_apps`.
    unsafe { defaults().setObject_forKey(Some(&list), &system) };
}
