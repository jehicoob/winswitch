//! Decide qué hacer con cada evento de teclado interceptado. Lógica pura, sin FFI.

pub mod keycode {
    pub const TAB: u16 = 48;
    pub const RETURN: u16 = 36;
    pub const ESCAPE: u16 = 53;
    pub const LEFT: u16 = 123;
    pub const RIGHT: u16 = 124;
    pub const DOWN: u16 = 125;
    pub const UP: u16 = 126;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    KeyDown,
    KeyUp,
    FlagsChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub command: bool,
    pub shift: bool,
    pub control: bool,
    pub option: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open {
        backwards: bool,
    },
    Next,
    Prev,
    Up,
    Down,
    Commit,
    Cancel,
    /// El puntero entra en el elemento `usize` del panel: solo lo selecciona.
    Hover(usize),
    /// Clic en el elemento `usize` del panel: lo selecciona y cambia a esa ventana.
    Click(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    /// `true` para tragarse el evento y que no llegue al sistema ni a la app activa.
    pub swallow: bool,
    pub command: Option<Command>,
}

impl Decision {
    const PASS: Self = Self {
        swallow: false,
        command: None,
    };
    const SWALLOW: Self = Self {
        swallow: true,
        command: None,
    };

    fn run(command: Command) -> Self {
        Self {
            swallow: true,
            command: Some(command),
        }
    }
}

/// Atajo de activación: Cmd+Tab (con o sin Shift), sin Control ni Option.
fn is_trigger(mods: Modifiers) -> bool {
    mods.command && !mods.control && !mods.option
}

pub fn decide(kind: EventKind, key: u16, mods: Modifiers, active: bool) -> Decision {
    match kind {
        EventKind::KeyDown if key == keycode::TAB && is_trigger(mods) => {
            if !active {
                Decision::run(Command::Open {
                    backwards: mods.shift,
                })
            } else if mods.shift {
                Decision::run(Command::Prev)
            } else {
                Decision::run(Command::Next)
            }
        }
        EventKind::KeyDown if active => match key {
            keycode::ESCAPE => Decision::run(Command::Cancel),
            keycode::RETURN => Decision::run(Command::Commit),
            keycode::LEFT => Decision::run(Command::Prev),
            keycode::RIGHT => Decision::run(Command::Next),
            keycode::UP => Decision::run(Command::Up),
            keycode::DOWN => Decision::run(Command::Down),
            // Con el selector abierto ninguna tecla debe llegar a la app activa.
            _ => Decision::SWALLOW,
        },
        // El KeyUp de Tab acompaña a un KeyDown que ya nos tragamos.
        EventKind::KeyUp if key == keycode::TAB && (active || mods.command) => Decision::SWALLOW,
        EventKind::KeyUp if active => Decision::SWALLOW,
        // Soltar Cmd confirma. El cambio de modificadores se deja pasar para que
        // las apps no se queden con Cmd «pegado».
        EventKind::FlagsChanged if active && !mods.command => Decision {
            swallow: false,
            command: Some(Command::Commit),
        },
        _ => Decision::PASS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: Modifiers = Modifiers {
        command: true,
        shift: false,
        control: false,
        option: false,
    };
    const CMD_SHIFT: Modifiers = Modifiers {
        command: true,
        shift: true,
        control: false,
        option: false,
    };
    const NONE: Modifiers = Modifiers {
        command: false,
        shift: false,
        control: false,
        option: false,
    };

    #[test]
    fn cmd_tab_opens_forward() {
        let d = decide(EventKind::KeyDown, keycode::TAB, CMD, false);
        assert_eq!(d, Decision::run(Command::Open { backwards: false }));
    }

    #[test]
    fn cmd_shift_tab_opens_backwards() {
        let d = decide(EventKind::KeyDown, keycode::TAB, CMD_SHIFT, false);
        assert_eq!(d, Decision::run(Command::Open { backwards: true }));
    }

    #[test]
    fn tab_while_active_cycles() {
        assert_eq!(
            decide(EventKind::KeyDown, keycode::TAB, CMD, true).command,
            Some(Command::Next)
        );
        assert_eq!(
            decide(EventKind::KeyDown, keycode::TAB, CMD_SHIFT, true).command,
            Some(Command::Prev)
        );
    }

    #[test]
    fn plain_tab_passes_through() {
        assert_eq!(
            decide(EventKind::KeyDown, keycode::TAB, NONE, false),
            Decision::PASS
        );
    }

    #[test]
    fn cmd_option_tab_is_not_ours() {
        let mods = Modifiers {
            option: true,
            ..CMD
        };
        assert_eq!(
            decide(EventKind::KeyDown, keycode::TAB, mods, false),
            Decision::PASS
        );
    }

    #[test]
    fn releasing_cmd_commits_without_swallowing() {
        let d = decide(EventKind::FlagsChanged, 55, NONE, true);
        assert_eq!(
            d,
            Decision {
                swallow: false,
                command: Some(Command::Commit)
            }
        );
    }

    #[test]
    fn releasing_shift_keeps_switcher_open() {
        assert_eq!(
            decide(EventKind::FlagsChanged, 56, CMD, true),
            Decision::PASS
        );
    }

    #[test]
    fn escape_cancels_and_other_keys_are_swallowed() {
        assert_eq!(
            decide(EventKind::KeyDown, keycode::ESCAPE, CMD, true).command,
            Some(Command::Cancel)
        );
        assert_eq!(decide(EventKind::KeyDown, 0, CMD, true), Decision::SWALLOW);
    }

    #[test]
    fn keys_pass_when_inactive() {
        assert_eq!(
            decide(EventKind::KeyDown, keycode::ESCAPE, NONE, false),
            Decision::PASS
        );
        assert_eq!(
            decide(EventKind::FlagsChanged, 55, NONE, false),
            Decision::PASS
        );
    }
}
