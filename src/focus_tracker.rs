//! Rastreador de foco: mantiene el historial (MRU) de ventanas enfocadas.
//!
//! - `AXObserver` por app: `AXFocusedWindowChanged` y `AXMainWindowChanged` detectan
//!   los cambios de ventana dentro de una app (clic, Cmd+`, ventana nueva…), y
//!   `AXApplicationActivated` los cambios de app.
//! - Notificaciones de `NSWorkspace`: lanzamiento y cierre de apps (para observar las
//!   nuevas) y activación (por si una app aún no tiene observador).
//!
//! Todo corre en el run loop principal.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidLaunchApplicationNotification,
    NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_application_services::{AXError, AXObserver, AXUIElement};
use objc2_core_foundation::{
    CFRetained, CFRunLoop, CFRunLoopSource, CFString, kCFRunLoopCommonModes,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSOperationQueue};

use crate::mru::Mru;
use crate::windows;

const NOTIFICATIONS: [&str; 3] = [
    "AXFocusedWindowChanged",
    "AXMainWindowChanged",
    "AXApplicationActivated",
];

struct AppObserver {
    _observer: CFRetained<AXObserver>,
    source: CFRetained<CFRunLoopSource>,
}

impl Drop for AppObserver {
    fn drop(&mut self) {
        if let Some(run_loop) = CFRunLoop::main() {
            // SAFETY: constante del sistema.
            run_loop.remove_source(Some(&self.source), unsafe { kCFRunLoopCommonModes });
        }
    }
}

type Token = Retained<ProtocolObject<dyn NSObjectProtocol>>;

thread_local! {
    static MRU: RefCell<Mru> = RefCell::new(Mru::default());
    static OBSERVERS: RefCell<HashMap<i32, AppObserver>> = RefCell::new(HashMap::new());
    static TOKENS: RefCell<Vec<Token>> = const { RefCell::new(Vec::new()) };
}

/// Empieza a observar. Requiere el permiso de Accesibilidad.
pub fn start() {
    // El orden en pantalla es la mejor pista de lo que usabas antes de abrir winswitch.
    for id in windows::visible_ids().into_iter().rev() {
        touch(id);
    }
    sync_observers();
    touch_frontmost();
    windows::discover();

    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let queue = NSOperationQueue::mainQueue();
    // SAFETY: constantes de nombres de notificación del sistema.
    let subscriptions: [(&_, fn()); 4] = unsafe {
        [
            (NSWorkspaceDidLaunchApplicationNotification, sync_observers),
            (
                NSWorkspaceDidTerminateApplicationNotification,
                sync_observers,
            ),
            (
                NSWorkspaceDidActivateApplicationNotification,
                touch_frontmost,
            ),
            (
                NSWorkspaceActiveSpaceDidChangeNotification,
                windows::discover,
            ),
        ]
    };
    for (name, handler) in subscriptions {
        let block = RcBlock::new(move |_notification: NonNull<NSNotification>| handler());
        // SAFETY: el bloque cumple la firma; la cola principal ejecuta en el hilo principal.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                Some(&queue),
                &block,
            )
        };
        TOKENS.with_borrow_mut(|tokens| tokens.push(token));
    }
}

pub fn touch(id: u32) {
    MRU.with_borrow_mut(|mru| mru.touch(id));
}

pub fn rank(id: u32) -> Option<usize> {
    MRU.with_borrow(|mru| mru.rank(id))
}

/// Marca como más reciente la ventana enfocada de la app activa.
pub fn touch_frontmost() {
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return;
    };
    if let Some(id) = windows::focused_window_id(app.processIdentifier()) {
        touch(id);
    }
}

/// Crea observadores para las apps nuevas y descarta los de las que se cerraron.
fn sync_observers() {
    let pids: Vec<i32> = windows::regular_apps()
        .iter()
        .map(|app| app.processIdentifier())
        .collect();
    OBSERVERS.with_borrow_mut(|observers| {
        observers.retain(|pid, _| pids.contains(pid));
        for pid in pids {
            if let std::collections::hash_map::Entry::Vacant(slot) = observers.entry(pid)
                && let Some(observer) = observe(pid)
            {
                slot.insert(observer);
            }
        }
    });
}

fn observe(pid: i32) -> Option<AppObserver> {
    let mut raw: *mut AXObserver = std::ptr::null_mut();
    // SAFETY: el callback cumple la firma de AXObserverCallback; `raw` es un puntero válido.
    let err = unsafe { AXObserver::create(pid, Some(on_notification), NonNull::from(&mut raw)) };
    if err != AXError::Success {
        return None;
    }
    // SAFETY: AXObserverCreate devuelve el observador con +1 retain.
    let observer = unsafe { CFRetained::from_raw(NonNull::new(raw)?) };
    // SAFETY: ver `windows::focus`.
    let app = unsafe { AXUIElement::new_application(pid) };
    for name in NOTIFICATIONS {
        // SAFETY: el refcon es el pid codificado como puntero; no se desreferencia.
        unsafe {
            observer.add_notification(
                &app,
                &CFString::from_static_str(name),
                pid as isize as *mut c_void,
            );
        }
    }
    // SAFETY: el observador es válido.
    let source = unsafe { observer.run_loop_source() };
    // SAFETY: constante del sistema.
    CFRunLoop::main()?.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
    Some(AppObserver {
        _observer: observer,
        source,
    })
}

unsafe extern "C-unwind" fn on_notification(
    _observer: NonNull<AXObserver>,
    element: NonNull<AXUIElement>,
    notification: NonNull<CFString>,
    refcon: *mut c_void,
) {
    // SAFETY: AX garantiza que los argumentos son válidos durante el callback.
    let (element, notification) = unsafe { (element.as_ref(), notification.as_ref()) };
    let id = if notification.to_string() == "AXApplicationActivated" {
        windows::focused_window_id(refcon as isize as i32)
    } else {
        windows::window_id(element)
    };
    if let Some(id) = id {
        touch(id);
    }
}
