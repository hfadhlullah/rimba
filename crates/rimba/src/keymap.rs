//! X keysyms to the Windows virtual-key codes CEF wants in a key event (`windows_key_code`; the
//! subset Chromium's `KeyboardCodeFromXKeysym` covers for a Latin keyboard). Off-screen panels
//! (`panel.rs`) get raw X key events and build CEF's from them.

/// The virtual-key code of `keysym`, or 0 for a key with none (text still arrives as a character).
pub fn windows_key_code(keysym: u64) -> i32 {
    match keysym {
        0x61..=0x7a => keysym as i32 - 0x61 + 0x41, // a-z
        0x41..=0x5a => keysym as i32,               // A-Z
        0x30..=0x39 => keysym as i32,               // 0-9
        0x20 => 0x20,
        // Shifted digits of a US layout still are the digit's key.
        0x21 => 0x31,
        0x40 => 0x32,
        0x23 => 0x33,
        0x24 => 0x34,
        0x25 => 0x35,
        0x5e => 0x36,
        0x26 => 0x37,
        0x2a => 0x38,
        0x28 => 0x39,
        0x29 => 0x30,
        0x3b | 0x3a => 0xba,
        0x3d | 0x2b => 0xbb,
        0x2c | 0x3c => 0xbc,
        0x2d | 0x5f => 0xbd,
        0x2e | 0x3e => 0xbe,
        0x2f | 0x3f => 0xbf,
        0x60 | 0x7e => 0xc0,
        0x5b | 0x7b => 0xdb,
        0x5c | 0x7c => 0xdc,
        0x5d | 0x7d => 0xdd,
        0x27 | 0x22 => 0xde,
        0xff08 => 0x08,                                     // BackSpace
        0xff09 | 0xfe20 => 0x09,                            // Tab, ISO_Left_Tab
        0xff0d | 0xff8d => 0x0d,                            // Return, KP_Enter
        0xff1b => 0x1b,                                     // Escape
        0xff50 => 0x24,                                     // Home
        0xff51 => 0x25,                                     // Left
        0xff52 => 0x26,                                     // Up
        0xff53 => 0x27,                                     // Right
        0xff54 => 0x28,                                     // Down
        0xff55 => 0x21,                                     // Prior
        0xff56 => 0x22,                                     // Next
        0xff57 => 0x23,                                     // End
        0xff63 => 0x2d,                                     // Insert
        0xffff => 0x2e,                                     // Delete
        0xffe1 | 0xffe2 => 0x10,                            // Shift
        0xffe3 | 0xffe4 => 0x11,                            // Control
        0xffe9 | 0xffea | 0xfe03 => 0x12,                   // Alt, AltGr
        0xffe5 => 0x14,                                     // Caps_Lock
        0xff7f => 0x90,                                     // Num_Lock
        0xffeb | 0xffec => 0x5b,                            // Super
        0xff67 => 0x5d,                                     // Menu
        0xffbe..=0xffd5 => 0x70 + (keysym as i32 - 0xffbe), // F1-F24
        0xffb0..=0xffb9 => 0x60 + (keysym as i32 - 0xffb0), // keypad 0-9
        0xffaa => 0x6a,
        0xffab => 0x6b,
        0xffad => 0x6d,
        0xffae => 0x6e,
        0xffaf => 0x6f,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::windows_key_code;

    #[test]
    fn letters_digits_and_editing_keys() {
        assert_eq!(windows_key_code('a' as u64), 0x41);
        assert_eq!(windows_key_code('A' as u64), 0x41);
        assert_eq!(windows_key_code('7' as u64), 0x37);
        assert_eq!(windows_key_code(0xff0d), 0x0d);
        assert_eq!(windows_key_code(0xff1b), 0x1b);
        assert_eq!(windows_key_code(0xffbe), 0x70);
        assert_eq!(windows_key_code(0x6f22), 0);
    }
}
