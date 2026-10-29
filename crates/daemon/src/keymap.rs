// SPDX-License-Identifier: GPL-3.0-only
//! Physical keys for shared mouse and keyboard (4.7), named as in the web's
//! `KeyboardEvent.code` so no platform's numbering leaks onto the wire: each
//! name with its Windows virtual key (and whether it is an extended key) and
//! its X keysym. Keys outside this table are not shared.

/// `(code, Windows virtual key, extended, X keysym)`.
pub const KEYS: &[(&str, u16, bool, &str)] = &[
    ("KeyA", 0x41, false, "a"),
    ("KeyB", 0x42, false, "b"),
    ("KeyC", 0x43, false, "c"),
    ("KeyD", 0x44, false, "d"),
    ("KeyE", 0x45, false, "e"),
    ("KeyF", 0x46, false, "f"),
    ("KeyG", 0x47, false, "g"),
    ("KeyH", 0x48, false, "h"),
    ("KeyI", 0x49, false, "i"),
    ("KeyJ", 0x4A, false, "j"),
    ("KeyK", 0x4B, false, "k"),
    ("KeyL", 0x4C, false, "l"),
    ("KeyM", 0x4D, false, "m"),
    ("KeyN", 0x4E, false, "n"),
    ("KeyO", 0x4F, false, "o"),
    ("KeyP", 0x50, false, "p"),
    ("KeyQ", 0x51, false, "q"),
    ("KeyR", 0x52, false, "r"),
    ("KeyS", 0x53, false, "s"),
    ("KeyT", 0x54, false, "t"),
    ("KeyU", 0x55, false, "u"),
    ("KeyV", 0x56, false, "v"),
    ("KeyW", 0x57, false, "w"),
    ("KeyX", 0x58, false, "x"),
    ("KeyY", 0x59, false, "y"),
    ("KeyZ", 0x5A, false, "z"),
    ("Digit0", 0x30, false, "0"),
    ("Digit1", 0x31, false, "1"),
    ("Digit2", 0x32, false, "2"),
    ("Digit3", 0x33, false, "3"),
    ("Digit4", 0x34, false, "4"),
    ("Digit5", 0x35, false, "5"),
    ("Digit6", 0x36, false, "6"),
    ("Digit7", 0x37, false, "7"),
    ("Digit8", 0x38, false, "8"),
    ("Digit9", 0x39, false, "9"),
    ("F1", 0x70, false, "F1"),
    ("F2", 0x71, false, "F2"),
    ("F3", 0x72, false, "F3"),
    ("F4", 0x73, false, "F4"),
    ("F5", 0x74, false, "F5"),
    ("F6", 0x75, false, "F6"),
    ("F7", 0x76, false, "F7"),
    ("F8", 0x77, false, "F8"),
    ("F9", 0x78, false, "F9"),
    ("F10", 0x79, false, "F10"),
    ("F11", 0x7A, false, "F11"),
    ("F12", 0x7B, false, "F12"),
    ("Enter", 0x0D, false, "Return"),
    ("Escape", 0x1B, false, "Escape"),
    ("Backspace", 0x08, false, "BackSpace"),
    ("Tab", 0x09, false, "Tab"),
    ("Space", 0x20, false, "space"),
    ("Minus", 0xBD, false, "minus"),
    ("Equal", 0xBB, false, "equal"),
    ("BracketLeft", 0xDB, false, "bracketleft"),
    ("BracketRight", 0xDD, false, "bracketright"),
    ("Backslash", 0xDC, false, "backslash"),
    ("Semicolon", 0xBA, false, "semicolon"),
    ("Quote", 0xDE, false, "apostrophe"),
    ("Backquote", 0xC0, false, "grave"),
    ("Comma", 0xBC, false, "comma"),
    ("Period", 0xBE, false, "period"),
    ("Slash", 0xBF, false, "slash"),
    ("IntlBackslash", 0xE2, false, "less"),
    ("CapsLock", 0x14, false, "Caps_Lock"),
    ("ShiftLeft", 0xA0, false, "Shift_L"),
    ("ShiftRight", 0xA1, false, "Shift_R"),
    ("ControlLeft", 0xA2, false, "Control_L"),
    ("ControlRight", 0xA3, true, "Control_R"),
    ("AltLeft", 0xA4, false, "Alt_L"),
    ("AltRight", 0xA5, true, "ISO_Level3_Shift"),
    ("MetaLeft", 0x5B, true, "Super_L"),
    ("MetaRight", 0x5C, true, "Super_R"),
    ("ContextMenu", 0x5D, true, "Menu"),
    ("ArrowUp", 0x26, true, "Up"),
    ("ArrowDown", 0x28, true, "Down"),
    ("ArrowLeft", 0x25, true, "Left"),
    ("ArrowRight", 0x27, true, "Right"),
    ("Home", 0x24, true, "Home"),
    ("End", 0x23, true, "End"),
    ("PageUp", 0x21, true, "Prior"),
    ("PageDown", 0x22, true, "Next"),
    ("Insert", 0x2D, true, "Insert"),
    ("Delete", 0x2E, true, "Delete"),
    ("PrintScreen", 0x2C, true, "Print"),
    ("NumLock", 0x90, true, "Num_Lock"),
    ("Numpad0", 0x60, false, "KP_0"),
    ("Numpad1", 0x61, false, "KP_1"),
    ("Numpad2", 0x62, false, "KP_2"),
    ("Numpad3", 0x63, false, "KP_3"),
    ("Numpad4", 0x64, false, "KP_4"),
    ("Numpad5", 0x65, false, "KP_5"),
    ("Numpad6", 0x66, false, "KP_6"),
    ("Numpad7", 0x67, false, "KP_7"),
    ("Numpad8", 0x68, false, "KP_8"),
    ("Numpad9", 0x69, false, "KP_9"),
    ("NumpadMultiply", 0x6A, false, "KP_Multiply"),
    ("NumpadAdd", 0x6B, false, "KP_Add"),
    ("NumpadSubtract", 0x6D, false, "KP_Subtract"),
    ("NumpadDecimal", 0x6E, false, "KP_Decimal"),
    ("NumpadDivide", 0x6F, true, "KP_Divide"),
    ("NumpadEnter", 0x0D, true, "KP_Enter"),
];

/// A key by its code name.
pub fn by_code(code: &str) -> Option<&'static (&'static str, u16, bool, &'static str)> {
    KEYS.iter().find(|k| k.0 == code)
}

/// The code for a key Windows reported (a low-level hook gives left/right
/// modifiers separately and marks extended keys such as the numpad's Enter).
pub fn code_of(vk: u16, extended: bool) -> Option<&'static str> {
    KEYS.iter()
        .find(|k| k.1 == vk && k.2 == extended)
        .or_else(|| KEYS.iter().find(|k| k.1 == vk))
        .map(|k| k.0)
}

/// The named key a phone understands for a code, for phones and tablets that
/// take keys through their keyboard or remote control rather than raw codes.
pub fn phone_key(code: &str) -> Option<&'static str> {
    Some(match code {
        "Enter" | "NumpadEnter" => "enter",
        "Backspace" => "backspace",
        "Delete" => "delete",
        "Escape" => "back",
        "Tab" => "tab",
        "ArrowUp" => "up",
        "ArrowDown" => "down",
        "ArrowLeft" => "left",
        "ArrowRight" => "right",
        "Home" => "home",
        "End" => "end",
        "PageUp" => "pageUp",
        "PageDown" => "pageDown",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_unique_and_round_trips_through_windows() {
        for (i, k) in KEYS.iter().enumerate() {
            assert!(KEYS[i + 1..].iter().all(|o| o.0 != k.0), "{} twice", k.0);
            assert_eq!(code_of(k.1, k.2), Some(k.0), "{}", k.0);
        }
        // The main Enter and the numpad's share a virtual key; the extended flag tells them apart.
        assert_eq!(code_of(0x0D, false), Some("Enter"));
        assert_eq!(code_of(0x0D, true), Some("NumpadEnter"));
        // Windows may mark arrows extended or not (numpad arrows); either way they're arrows.
        assert_eq!(code_of(0x26, false), Some("ArrowUp"));
        assert_eq!(code_of(0x07, false), None);
        assert_eq!(by_code("KeyQ").map(|k| k.3), Some("q"));
        assert_eq!(phone_key("Escape"), Some("back"));
        assert_eq!(phone_key("KeyA"), None);
    }
}
