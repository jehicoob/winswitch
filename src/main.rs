//! winswitch: selector de ventanas estilo Windows (Alt+Tab) para macOS con Cmd+Tab.

mod event_tap;
mod focus_tracker;
mod input;
mod login_item;
mod menu_bar;
mod mru;
mod native_hotkey;
mod permissions;
mod selection;
mod skylight;
mod switcher;
mod thumbnails;
mod ui;
mod windows;

use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// Cada cuánto se vuelve a comprobar el permiso de Accesibilidad mientras falta.
const PERMISSION_POLL: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = run_cli(&args) {
        std::process::exit(code);
    }

    let mtm = MainThreadMarker::new().expect("winswitch debe arrancar en el hilo principal");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    windows::init_ax_timeout();
    switcher::init(mtm);
    menu_bar::install(mtm);

    if permissions::accessibility_trusted(true) {
        start();
    } else {
        menu_bar::set_status("Falta el permiso de Accesibilidad");
        eprintln!(
            "winswitch: concede el permiso en Ajustes del Sistema › Privacidad y seguridad › \
             Accesibilidad. Se activará solo en cuanto lo hagas."
        );
        schedule_permission_check();
    }

    app.run();
    native_hotkey::set_enabled(true);
}

/// Opciones de línea de comandos. Devuelve el código de salida si hay que terminar.
fn run_cli(args: &[String]) -> Option<i32> {
    match args.first().map(String::as_str) {
        None => None,
        Some("--version") => {
            println!("winswitch {}", env!("CARGO_PKG_VERSION"));
            Some(0)
        }
        Some("--restore-native") => {
            native_hotkey::set_enabled(true);
            println!(
                "Cmd+Tab nativo restaurado (activo: {}).",
                native_hotkey::is_enabled()
            );
            Some(0)
        }
        Some("--disable-login-item") => match login_item::set_enabled(false) {
            Ok(()) => Some(0),
            Err(err) => {
                eprintln!("winswitch: {err}");
                Some(1)
            }
        },
        Some(other) => {
            eprintln!(
                "Opción desconocida: {other}\n\
                 Uso: winswitch [--version | --restore-native | --disable-login-item]"
            );
            Some(2)
        }
    }
}

fn start() {
    if let Err(err) = event_tap::install() {
        eprintln!("winswitch: {err}");
        menu_bar::set_status("Error: no se pudo interceptar el teclado");
        return;
    }
    // Solo con el tap ya instalado: así nunca te quedas sin ningún Cmd+Tab.
    native_hotkey::take_over();
    focus_tracker::start();
    // Previsualizaciones: la primera vez macOS muestra su diálogo; sin permiso, se ven iconos.
    thumbnails::request_permission();
    menu_bar::set_status("Activo: Cmd+Tab cambia de ventana");
    eprintln!("winswitch activo.");
}

fn schedule_permission_check() {
    let when = DispatchTime::try_from(PERMISSION_POLL).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, || {
        if permissions::accessibility_trusted(false) {
            start();
        } else {
            schedule_permission_check();
        }
    });
}
