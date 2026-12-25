//! Controlador del selector: recibe comandos y coordina ventanas, selección y panel.
//! Todo se ejecuta en el hilo principal (cola main de GCD y run loop principal).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::MainThreadMarker;
use objc2_app_kit::NSImage;
use objc2_core_graphics::CGWindowID;

use crate::input::Command;
use crate::selection::Selection;
use crate::settings;
use crate::thumbnails;
use crate::ui::{self, SwitcherPanel};
use crate::windows::{self, WindowInfo};

/// Retraso antes de mostrar el panel: un Cmd+Tab rápido cambia de ventana sin parpadeo.
const SHOW_DELAY: Duration = Duration::from_millis(120);

thread_local! {
    /// Lo lee el callback del event tap de forma síncrona para decidir si se traga teclas.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static STATE: RefCell<Option<Switcher>> = const { RefCell::new(None) };
}

struct Switcher {
    panel: SwitcherPanel,
    windows: Vec<WindowInfo>,
    selection: Option<Selection>,
    session: u64,
    visible: bool,
}

pub fn init(mtm: MainThreadMarker) {
    STATE.with_borrow_mut(|state| {
        *state = Some(Switcher {
            panel: SwitcherPanel::new(mtm),
            windows: Vec::new(),
            selection: None,
            session: 0,
            visible: false,
        });
    });
}

/// Cierra el selector sin cambiar de ventana (p. ej. si se pierde el permiso).
pub fn cancel() {
    dispatch(Command::Cancel);
}

pub fn is_active() -> bool {
    ACTIVE.get()
}

/// Llamado desde el event tap: actualiza el estado síncrono y encola el trabajo
/// pesado para que el callback vuelva enseguida (macOS desactiva taps lentos).
pub fn dispatch(command: Command) {
    match command {
        Command::Open { .. } => ACTIVE.set(true),
        Command::Commit | Command::Cancel | Command::Click(_) => ACTIVE.set(false),
        _ => {}
    }
    DispatchQueue::main().exec_async(move || handle(command));
}

fn handle(command: Command) {
    STATE.with_borrow_mut(|state| {
        let Some(s) = state.as_mut() else { return };
        match command {
            Command::Open { backwards } => s.open(backwards),
            Command::Next => s.update(Selection::next),
            Command::Prev => s.update(Selection::prev),
            Command::Up => {
                let columns = s.panel.columns();
                s.update(|sel| sel.move_rows(columns, false));
            }
            Command::Down => {
                let columns = s.panel.columns();
                s.update(|sel| sel.move_rows(columns, true));
            }
            Command::Commit => s.commit(),
            Command::Cancel => s.close(),
            Command::Hover(index) => {
                if let Some(sel) = s.selection.as_mut() {
                    sel.set(index);
                    // El puntero ya está encima: desplazar la lista lo dejaría sobre otra.
                    s.panel.select(sel.index(), false);
                }
            }
            Command::Click(index) => {
                if let Some(sel) = s.selection.as_mut() {
                    sel.set(index);
                }
                s.commit();
            }
        }
    });
}

/// Llega una miniatura nueva: si el panel está visible y muestra esa ventana, se actualiza.
fn thumbnail_ready(id: CGWindowID, image: &NSImage) {
    STATE.with_borrow(|state| {
        let Some(s) = state.as_ref() else { return };
        if !s.visible {
            return;
        }
        if let Some(index) = s.windows.iter().position(|w| w.id == id) {
            s.panel.set_thumbnail(index, image);
        }
    });
}

fn show_if_current(session: u64) {
    STATE.with_borrow_mut(|state| {
        let Some(s) = state.as_mut() else { return };
        if s.session != session || !is_active() {
            return;
        }
        if let Some(sel) = s.selection {
            s.panel.show(&s.windows, sel.index());
            s.visible = true;
        }
    });
}

impl Switcher {
    fn open(&mut self, backwards: bool) {
        self.session += 1;
        let screen = settings::active_screen_only().then(ui::active_screen_bounds);
        self.windows = windows::list(screen.flatten());
        self.selection = Selection::open(self.windows.len(), backwards);
        if !thumbnails::has_permission() {
            thumbnails::clear();
        }
        let private = windows::unshareable_ids();
        let ids: HashSet<CGWindowID> = self
            .windows
            .iter()
            .map(|w| w.id)
            .filter(|id| !private.contains(id))
            .collect();
        thumbnails::retain_only(&ids);
        // Una minimizada no se dibuja: vale más su última miniatura que una captura vacía.
        let to_capture = self
            .windows
            .iter()
            .filter(|w| !w.minimized || thumbnails::cached(w.id).is_none())
            .map(|w| w.id)
            .filter(|id| ids.contains(id))
            .collect();
        thumbnails::capture(to_capture, thumbnail_ready);
        if self.selection.is_none() {
            ACTIVE.set(false);
            return;
        }
        let session = self.session;
        let when = DispatchTime::try_from(SHOW_DELAY).unwrap_or(DispatchTime::NOW);
        if DispatchQueue::main()
            .after(when, move || show_if_current(session))
            .is_err()
        {
            show_if_current(session);
        }
    }

    fn update(&mut self, change: impl FnOnce(&mut Selection)) {
        if let Some(sel) = self.selection.as_mut() {
            change(sel);
            if self.visible {
                self.panel.select(sel.index(), true);
            }
        }
    }

    fn commit(&mut self) {
        let target = self.selection.and_then(|sel| self.windows.get(sel.index()));
        if let Some(window) = target {
            windows::focus(window);
        }
        self.close();
    }

    fn close(&mut self) {
        ACTIVE.set(false);
        if self.visible {
            self.panel.hide();
            self.visible = false;
        }
        self.windows.clear();
        self.selection = None;
    }
}
