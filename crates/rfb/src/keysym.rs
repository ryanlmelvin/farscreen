// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! X11 keysyms, the numbers a key event names a key by. From X11's
//! `keysymdef.h`, which the RFB specification defers to.

pub const BACKSPACE: u32 = 0xff08;
pub const TAB: u32 = 0xff09;
pub const RETURN: u32 = 0xff0d;
pub const PAUSE: u32 = 0xff13;
pub const SCROLL_LOCK: u32 = 0xff14;
pub const ESCAPE: u32 = 0xff1b;
pub const HOME: u32 = 0xff50;
pub const LEFT: u32 = 0xff51;
pub const UP: u32 = 0xff52;
pub const RIGHT: u32 = 0xff53;
pub const DOWN: u32 = 0xff54;
pub const PAGE_UP: u32 = 0xff55;
pub const PAGE_DOWN: u32 = 0xff56;
pub const END: u32 = 0xff57;
pub const PRINT: u32 = 0xff61;
pub const INSERT: u32 = 0xff63;
pub const MENU: u32 = 0xff67;
pub const NUM_LOCK: u32 = 0xff7f;
/// F1; F2 to F24 follow it in order.
pub const F1: u32 = 0xffbe;
pub const SHIFT_L: u32 = 0xffe1;
pub const SHIFT_R: u32 = 0xffe2;
pub const CONTROL_L: u32 = 0xffe3;
pub const CONTROL_R: u32 = 0xffe4;
pub const CAPS_LOCK: u32 = 0xffe5;
pub const META_L: u32 = 0xffe7;
pub const META_R: u32 = 0xffe8;
pub const ALT_L: u32 = 0xffe9;
pub const ALT_R: u32 = 0xffea;
pub const SUPER_L: u32 = 0xffeb;
pub const SUPER_R: u32 = 0xffec;
pub const DELETE: u32 = 0xffff;

/// The keysym for a character: Latin-1 characters are their own code, and
/// every other one is its Unicode code point with bit 24 set. Control
/// characters have none.
pub fn for_char(c: char) -> Option<u32> {
    match u32::from(c) {
        code @ (0x20..=0x7e | 0xa0..=0xff) => Some(code),
        code if code >= 0x100 => Some(0x0100_0000 | code),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_map_as_x11_defines() {
        assert_eq!(for_char('a'), Some(0x61));
        assert_eq!(for_char('é'), Some(0xe9));
        assert_eq!(for_char('€'), Some(0x0100_20ac));
        assert_eq!(for_char('\u{3}'), None);
        assert_eq!(for_char('\u{7f}'), None);
    }
}
