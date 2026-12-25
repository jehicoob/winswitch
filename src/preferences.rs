//! Ventana de ajustes. Cada control se aplica al momento, sin botón de guardar.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSGridCellPlacement, NSGridRowAlignment, NSGridView,
    NSPopUpButton, NSStackView, NSTextField, NSView, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSFileManager, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};

use crate::settings::{self, Choice, Size, Theme};
use crate::{login_item, menu_bar, strings, windows};

/// Idiomas del menú; el primero sigue al sistema.
const LANGUAGES: [Option<&str>; 3] = [None, Some("es"), Some("en")];
const THEMES: [Theme; 3] = [Theme::Dark, Theme::Light, Theme::System];
const SIZES: [Size; 3] = [Size::Small, Size::Medium, Size::Large];
const MARGIN: f64 = 24.0;

struct Preferences {
    window: Retained<NSWindow>,
    target: Retained<Target>,
}

thread_local! {
    static PREFERENCES: RefCell<Option<Preferences>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject no impone requisitos a sus subclases y no implementamos Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WinswitchPreferencesTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        // SAFETY (todas las acciones): firma estándar `- (void)action:(id)sender`.
        #[unsafe(method(languageChanged:))]
        fn language_changed(&self, sender: &NSPopUpButton) {
            if let Some(code) = selected(sender, &LANGUAGES) {
                settings::set_language(code);
            }
        }

        // SAFETY: ver arriba.
        #[unsafe(method(themeChanged:))]
        fn theme_changed(&self, sender: &NSPopUpButton) {
            if let Some(theme) = selected(sender, &THEMES) {
                theme.save();
            }
        }

        // SAFETY: ver arriba.
        #[unsafe(method(sizeChanged:))]
        fn size_changed(&self, sender: &NSPopUpButton) {
            if let Some(size) = selected(sender, &SIZES) {
                size.save();
            }
        }

        // SAFETY: ver arriba.
        #[unsafe(method(allSpacesChanged:))]
        fn all_spaces_changed(&self, sender: &NSButton) {
            settings::set_all_spaces(is_on(sender));
            windows::discover();
        }

        // SAFETY: ver arriba.
        #[unsafe(method(activeScreenChanged:))]
        fn active_screen_changed(&self, sender: &NSButton) {
            settings::set_active_screen_only(is_on(sender));
        }

        // SAFETY: ver arriba.
        #[unsafe(method(loginChanged:))]
        fn login_changed(&self, sender: &NSButton) {
            if let Err(err) = login_item::set_enabled(is_on(sender)) {
                eprintln!("winswitch: no se pudo cambiar el arranque al iniciar sesión: {err}");
            }
            set_on(sender, login_item::is_enabled());
            menu_bar::refresh_login_item();
        }

        // SAFETY: ver arriba. El identificador de la app va en `representedObject`.
        #[unsafe(method(excludeApp:))]
        fn exclude_app(&self, sender: &NSPopUpButton) {
            let id = sender
                .selectedItem()
                .and_then(|item| item.representedObject())
                .and_then(|id| id.downcast::<NSString>().ok());
            if let Some(id) = id {
                let mut excluded = settings::excluded_apps();
                excluded.push(id.to_string());
                settings::set_excluded_apps(&excluded);
                rebuild(self.mtm());
            }
        }

        // SAFETY: ver arriba. La etiqueta es la posición en la lista.
        #[unsafe(method(includeApp:))]
        fn include_app(&self, sender: &NSButton) {
            let mut excluded = settings::excluded_apps();
            if let Ok(index) = usize::try_from(sender.tag())
                && index < excluded.len()
            {
                excluded.remove(index);
                settings::set_excluded_apps(&excluded);
                rebuild(self.mtm());
            }
        }
    }
);

pub fn show(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let window = PREFERENCES.with_borrow_mut(|slot| {
        slot.get_or_insert_with(|| {
            // SAFETY: `init` de NSObject.
            let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
            Preferences {
                window: make_window(mtm),
                target,
            }
        })
        .window
        .clone()
    });
    if !window.isVisible() {
        rebuild(mtm);
        window.center();
    }
    // winswitch no tiene icono en el Dock: sin activarla, la ventana saldría detrás.
    NSApplication::sharedApplication(mtm).activate();
    window.makeKeyAndOrderFront(None);
    window
}

fn make_window(mtm: MainThreadMarker) -> Retained<NSWindow> {
    // SAFETY: inicializador designado; la ventana la retiene PREFERENCES.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::ZERO,
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: la ventana pertenece a PREFERENCES; no se libera al cerrarse.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(strings::settings_title()));
    window
}

/// Dibuja los controles con los ajustes actuales. La lista de apps cambia de tamaño, así
/// que es más simple rehacer el contenido que moverlo.
fn rebuild(mtm: MainThreadMarker) {
    PREFERENCES.with_borrow(|slot| {
        let Some(Preferences { window, target }) = slot else {
            return;
        };
        let grid = make_grid(target, mtm);
        let size = grid.fittingSize();
        let content = NSSize::new(size.width + 2.0 * MARGIN, size.height + 2.0 * MARGIN);
        grid.setFrame(NSRect::new(NSPoint::new(MARGIN, MARGIN), size));
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, content));
        view.addSubview(&grid);
        // Crece hacia abajo: la barra de título no se mueve.
        let mut frame = window.frameRectForContentRect(NSRect::new(NSPoint::ZERO, content));
        let old = window.frame();
        frame.origin = NSPoint::new(
            old.origin.x,
            old.origin.y + old.size.height - frame.size.height,
        );
        window.setContentView(Some(&view));
        window.setFrame_display(frame, true);
    });
}

fn make_grid(target: &Target, mtm: MainThreadMarker) -> Retained<NSGridView> {
    let popup = |titles: &[&str], index: Option<usize>, action: Sel| {
        let button =
            NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
        for title in titles {
            button.addItemWithTitle(&NSString::from_str(title));
        }
        button.selectItemAtIndex(index.unwrap_or(0) as isize);
        // SAFETY: el destino vive en PREFERENCES mientras exista la ventana.
        unsafe {
            button.setTarget(Some(target));
            button.setAction(Some(action));
        }
        button
    };
    let checkbox = |title: &str, on: bool, action: Sel| {
        // SAFETY: ver arriba.
        let button = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(title),
                Some(target),
                Some(action),
                mtm,
            )
        };
        set_on(&button, on);
        button
    };
    let label = |text: &str| NSTextField::labelWithString(&NSString::from_str(text), mtm);
    let note = |text: &str| {
        let field = label(text);
        field.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
        field
    };

    let grid = NSGridView::gridViewWithNumberOfColumns_rows(2, 0, mtm);
    let row = |title: &str, view: &NSView| {
        let title = label(title);
        grid.addRowWithViews(&NSArray::<NSView>::from_slice(&[&title, view]))
    };
    // El primero de cada grupo deja aire encima; los siguientes van pegados a él.
    let group = |title: &str, view: &NSView| {
        let row = row(title, view);
        if grid.numberOfRows() > 1 {
            row.setTopPadding(10.0);
        }
    };

    let language = settings::language();
    group(
        strings::language(),
        &popup(
            &[strings::language_system(), "Español", "English"],
            LANGUAGES
                .iter()
                .position(|code| *code == language.as_deref()),
            sel!(languageChanged:),
        ),
    );
    row("", &note(strings::language_note()));
    group(
        strings::appearance(),
        &popup(
            &[
                strings::appearance_dark(),
                strings::appearance_light(),
                strings::appearance_system(),
            ],
            THEMES.iter().position(|theme| *theme == Theme::load()),
            sel!(themeChanged:),
        ),
    );
    group(
        strings::thumbnails(),
        &popup(
            &[
                strings::size_small(),
                strings::size_medium(),
                strings::size_large(),
            ],
            SIZES.iter().position(|size| *size == Size::load()),
            sel!(sizeChanged:),
        ),
    );
    group(
        strings::windows(),
        &checkbox(
            strings::all_spaces(),
            settings::all_spaces(),
            sel!(allSpacesChanged:),
        ),
    );
    row(
        "",
        &checkbox(
            strings::active_screen(),
            settings::active_screen_only(),
            sel!(activeScreenChanged:),
        ),
    );

    let excluded = settings::excluded_apps();
    if excluded.is_empty() {
        group(strings::excluded(), &note(strings::none_excluded()));
    }
    for (index, id) in excluded.iter().enumerate() {
        // SAFETY: ver arriba.
        let remove = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(strings::include_again()),
                Some(target),
                Some(sel!(includeApp:)),
                mtm,
            )
        };
        remove.setTag(index as isize);
        let entry = NSStackView::stackViewWithViews(
            &NSArray::<NSView>::from_slice(&[&label(&app_name(id)), &remove]),
            mtm,
        );
        if index == 0 {
            group(strings::excluded(), &entry);
        } else {
            row("", &entry);
        }
    }
    row("", &exclude_menu(target, &excluded, mtm));

    group(
        strings::startup(),
        &checkbox(
            strings::open_at_login(),
            login_item::is_enabled(),
            sel!(loginChanged:),
        ),
    );
    grid.setRowSpacing(6.0);
    grid.setColumnSpacing(10.0);
    grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
    grid.columnAtIndex(0)
        .setXPlacement(NSGridCellPlacement::Trailing);
    grid
}

/// Botón que despliega las apps abiertas que aún no están excluidas.
fn exclude_menu(
    target: &Target,
    excluded: &[String],
    mtm: MainThreadMarker,
) -> Retained<NSPopUpButton> {
    let button =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, true);
    // En un menú desplegable, el primer elemento es el título del botón.
    button.addItemWithTitle(&NSString::from_str(strings::exclude_app()));
    let mut apps: Vec<(String, String)> = windows::regular_apps()
        .iter()
        .filter_map(|app| {
            let id = app.bundleIdentifier()?.to_string();
            Some((app.localizedName()?.to_string(), id))
        })
        .filter(|(_, id)| !excluded.contains(id))
        .collect();
    apps.sort_by_key(|(name, _)| name.to_lowercase());
    for (name, id) in apps {
        button.addItemWithTitle(&NSString::from_str(&name));
        if let Some(item) = button.lastItem() {
            // SAFETY: cualquier objeto vale como `representedObject`.
            unsafe { item.setRepresentedObject(Some(&NSString::from_str(&id))) };
        }
    }
    // SAFETY: ver `make_grid`.
    unsafe {
        button.setTarget(Some(target));
        button.setAction(Some(sel!(excludeApp:)));
    }
    button
}

/// Nombre visible de una app a partir de su identificador; si no está instalada, este.
fn app_name(id: &str) -> String {
    NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))
        .and_then(|url| url.path())
        .map(|path| {
            NSFileManager::defaultManager()
                .displayNameAtPath(&path)
                .to_string()
        })
        .unwrap_or_else(|| id.to_owned())
}

fn selected<T: Copy>(popup: &NSPopUpButton, values: &[T]) -> Option<T> {
    let index = usize::try_from(popup.indexOfSelectedItem()).ok()?;
    values.get(index).copied()
}

fn is_on(button: &NSButton) -> bool {
    button.state() == NSControlStateValueOn
}

fn set_on(button: &NSButton, on: bool) {
    button.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}
