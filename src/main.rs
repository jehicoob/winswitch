//! winswitch: selector de ventanas para macOS con Cmd+Tab.

mod event_tap;
mod focus_tracker;
mod input;
mod layout;
mod login_item;
mod menu_bar;
mod mru;
mod native_hotkey;
mod permissions;
mod preferences;
mod selection;
#[cfg(feature = "selftest")]
mod selftest;
mod settings;
mod skylight;
mod spaces;
mod strings;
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
/// Cada cuánto se vigila, con winswitch activo, que el permiso y el event tap sigan vivos.
const WATCHDOG_POLL: Duration = Duration::from_secs(3);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = run_cli(&args) {
        std::process::exit(code);
    }

    let mtm = MainThreadMarker::new().expect("winswitch debe arrancar en el hilo principal");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    #[cfg(feature = "selftest")]
    if selftest::run(&app, mtm) {
        return;
    }

    windows::init_ax_timeout();
    switcher::init(mtm);
    menu_bar::install(mtm);

    if permissions::accessibility_trusted(true) {
        start();
    } else {
        menu_bar::set_status(strings::missing_permission());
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
            if native_hotkey::is_enabled() {
                println!("{}", strings::native_restored());
                Some(0)
            } else {
                eprintln!("{}", strings::native_not_restored());
                Some(1)
            }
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
                "{} {other}\n{}",
                strings::unknown_option(),
                strings::usage()
            );
            Some(2)
        }
    }
}

fn start() {
    if let Err(err) = event_tap::install() {
        eprintln!("winswitch: {err}");
        menu_bar::set_status(strings::keyboard_error());
        schedule_permission_check();
        return;
    }
    // Solo con el tap ya instalado: así nunca te quedas sin ningún Cmd+Tab.
    native_hotkey::take_over();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        focus_tracker::start();
        // Previsualizaciones: la primera vez macOS muestra su diálogo; sin permiso, iconos.
        thumbnails::request_permission();
    });
    menu_bar::set_status(strings::active());
    eprintln!("winswitch activo.");
    schedule_watchdog();
}

/// Si se retira Accesibilidad o macOS no reactiva el tap, winswitch se aparta: devuelve el
/// Cmd+Tab nativo (nunca te quedas sin ninguno) y espera a recuperar el permiso.
fn schedule_watchdog() {
    let when = DispatchTime::try_from(WATCHDOG_POLL).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, || {
        if !thumbnails::has_permission() {
            thumbnails::clear();
        }
        if permissions::accessibility_trusted(false) && event_tap::is_healthy() {
            schedule_watchdog();
            return;
        }
        if switcher::is_active() {
            switcher::cancel();
        }
        event_tap::uninstall();
        native_hotkey::set_enabled(true);
        menu_bar::set_status(strings::permission_lost());
        eprintln!("winswitch: sin Accesibilidad; Cmd+Tab nativo restaurado hasta recuperarlo.");
        schedule_permission_check();
    });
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
