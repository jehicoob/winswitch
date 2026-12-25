//! Icono en la barra de menús: estado, arranque al iniciar sesión, permiso de
//! previsualizaciones y salir.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem,
    NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSWorkspace,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, NSURL};

use crate::{login_item, native_hotkey, preferences, strings, thumbnails};

const SCREEN_RECORDING_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

fn open_screen_recording_settings() {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(SCREEN_RECORDING_SETTINGS)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

define_class!(
    // SAFETY: NSObject no impone requisitos a sus subclases y no implementamos Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "WinswitchMenuTarget"]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    impl MenuTarget {
        // SAFETY: firma de acción estándar de AppKit (`- (void)action:(id)sender`).
        #[unsafe(method(toggleLoginItem:))]
        fn toggle_login_item(&self, _sender: Option<&AnyObject>) {
            if let Err(err) = login_item::set_enabled(!login_item::is_enabled()) {
                eprintln!("winswitch: no se pudo cambiar el arranque al iniciar sesión: {err}");
            }
            refresh_login_item();
        }

        // SAFETY: ver arriba.
        #[unsafe(method(enablePreviews:))]
        fn enable_previews(&self, _sender: Option<&AnyObject>) {
            // La primera vez muestra el diálogo del sistema; después abrimos el panel de Ajustes.
            if !thumbnails::request_permission() {
                open_screen_recording_settings();
            }
        }

        // SAFETY: ver arriba.
        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _sender: Option<&AnyObject>) {
            preferences::show(self.mtm());
        }

        // SAFETY: ver arriba.
        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            // `terminate` termina el proceso sin volver a `main`: restauramos antes.
            native_hotkey::set_enabled(true);
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject.
        unsafe { msg_send![super(this), init] }
    }
}

/// Retiene lo que AppKit solo referencia de forma débil (el target de los ítems).
struct MenuBar {
    _status_item: Retained<NSStatusItem>,
    _target: Retained<MenuTarget>,
    status_line: Retained<NSMenuItem>,
    login_item: Retained<NSMenuItem>,
}

thread_local! {
    static MENU_BAR: RefCell<Option<MenuBar>> = const { RefCell::new(None) };
}

pub fn install(mtm: MainThreadMarker) {
    let status_item =
        NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status_item.button(mtm) {
        let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str("rectangle.on.rectangle"),
            Some(&NSString::from_str("winswitch")),
        );
        match symbol {
            Some(image) => {
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            None => button.setTitle(&NSString::from_str("⧉")),
        }
    }

    let target = MenuTarget::new(mtm);
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);

    let version = format!("winswitch {}", env!("CARGO_PKG_VERSION"));
    let title = item(mtm, &version, None, "");
    title.setEnabled(false);
    menu.addItem(&title);

    let status_line = item(mtm, strings::starting(), None, "");
    status_line.setEnabled(false);
    menu.addItem(&status_line);

    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let settings = item(mtm, strings::settings(), Some(sel!(showSettings:)), ",");
    menu.addItem(&settings);
    let login = item(
        mtm,
        strings::open_at_login(),
        Some(sel!(toggleLoginItem:)),
        "",
    );
    menu.addItem(&login);

    let previews = (!thumbnails::has_permission()).then(|| {
        let entry = item(
            mtm,
            strings::enable_previews(),
            Some(sel!(enablePreviews:)),
            "",
        );
        entry.setToolTip(Some(&NSString::from_str(strings::enable_previews_hint())));
        menu.addItem(&entry);
        entry
    });

    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let quit = item(mtm, strings::quit(), Some(sel!(quit:)), "q");
    menu.addItem(&quit);

    for entry in [
        Some(&settings),
        Some(&login),
        previews.as_ref(),
        Some(&quit),
    ]
    .into_iter()
    .flatten()
    {
        // SAFETY: el target vive en MENU_BAR mientras exista el menú.
        unsafe { entry.setTarget(Some(&target)) };
    }
    status_item.setMenu(Some(&menu));

    MENU_BAR.with_borrow_mut(|slot| {
        *slot = Some(MenuBar {
            _status_item: status_item,
            _target: target,
            status_line,
            login_item: login,
        });
    });
    refresh_login_item();
}

pub fn set_status(text: &str) {
    MENU_BAR.with_borrow(|bar| {
        if let Some(bar) = bar {
            bar.status_line.setTitle(&NSString::from_str(text));
        }
    });
}

pub fn refresh_login_item() {
    let state = if login_item::is_enabled() {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    };
    MENU_BAR.with_borrow(|bar| {
        if let Some(bar) = bar {
            bar.login_item.setState(state);
        }
    });
}

fn item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<objc2::runtime::Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: la acción, si la hay, la implementa MenuTarget.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    }
}
