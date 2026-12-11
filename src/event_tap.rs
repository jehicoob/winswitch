//! Event tap de sesión que intercepta Cmd+Tab y las teclas del selector.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, kCFRunLoopCommonModes};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventMask, CGEventTapLocation, CGEventTapOptions,
    CGEventTapPlacement, CGEventTapProxy, CGEventType,
};

use crate::input::{self, EventKind, Modifiers};
use crate::switcher;

thread_local! {
    static TAP: RefCell<Option<CFRetained<CFMachPort>>> = const { RefCell::new(None) };
}

/// Instala el tap en el run loop principal. Falla si falta el permiso de Accesibilidad.
pub fn install() -> Result<(), &'static str> {
    let mask: CGEventMask = [
        CGEventType::KeyDown,
        CGEventType::KeyUp,
        CGEventType::FlagsChanged,
    ]
    .iter()
    .fold(0, |mask, ty| mask | (1 << ty.0));

    // SAFETY: el callback cumple la firma de CGEventTapCallBack y no usa `user_info`.
    let tap = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            mask,
            Some(on_event),
            std::ptr::null_mut(),
        )
    }
    .ok_or("CGEventTapCreate falló: ¿falta el permiso de Accesibilidad?")?;

    let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0)
        .ok_or("no se pudo crear la fuente del run loop")?;
    let run_loop = CFRunLoop::main().ok_or("no hay run loop principal")?;
    // SAFETY: constante del sistema.
    run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
    CGEvent::tap_enable(&tap, true);
    TAP.with_borrow_mut(|slot| *slot = Some(tap));
    Ok(())
}

unsafe extern "C-unwind" fn on_event(
    _proxy: CGEventTapProxy,
    ty: CGEventType,
    event: NonNull<CGEvent>,
    _user_info: *mut c_void,
) -> *mut CGEvent {
    let passthrough = event.as_ptr();

    // macOS desactiva el tap si el callback tarda o por entrada segura: lo reactivamos.
    if ty == CGEventType::TapDisabledByTimeout || ty == CGEventType::TapDisabledByUserInput {
        TAP.with_borrow(|tap| {
            if let Some(tap) = tap {
                CGEvent::tap_enable(tap, true);
            }
        });
        return passthrough;
    }

    let kind = match ty {
        CGEventType::KeyDown => EventKind::KeyDown,
        CGEventType::KeyUp => EventKind::KeyUp,
        CGEventType::FlagsChanged => EventKind::FlagsChanged,
        _ => return passthrough,
    };

    // SAFETY: CoreGraphics garantiza que el evento es válido durante el callback.
    let event_ref = unsafe { event.as_ref() };
    let flags = CGEvent::flags(Some(event_ref));
    let mods = Modifiers {
        command: flags.contains(CGEventFlags::MaskCommand),
        shift: flags.contains(CGEventFlags::MaskShift),
        control: flags.contains(CGEventFlags::MaskControl),
        option: flags.contains(CGEventFlags::MaskAlternate),
    };
    let key =
        CGEvent::integer_value_field(Some(event_ref), CGEventField::KeyboardEventKeycode) as u16;

    let decision = input::decide(kind, key, mods, switcher::is_active());
    if let Some(command) = decision.command {
        switcher::dispatch(command);
    }
    if decision.swallow {
        std::ptr::null_mut()
    } else {
        passthrough
    }
}
