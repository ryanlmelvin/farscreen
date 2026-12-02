// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! From a key on this keyboard to the keysym sent to the Mac.

use farscreen_rfb::keysym;
use winit::keyboard::{Key, KeyLocation, NamedKey};

/// The keysyms a Mac takes for its Command key, left and right: Alt.
///
/// Reported from a real Mac on 2026-12-02: a key sent as Alt_L acted as Command
/// (macOS Screen Sharing announcing RFB 3.889). It is also the convention of the
/// open macOS server in LibVNCServer 0.9.14, `examples/mac.c`, descended from
/// OSXvnc, whose key table sends Alt to Command and Meta to Option.
pub const COMMAND: [u32; 2] = [keysym::ALT_L, keysym::ALT_R];

/// The keysyms for the Mac's Option key: Meta, by that same table. No real Mac
/// has confirmed this half yet.
pub const OPTION: [u32; 2] = [keysym::META_L, keysym::META_R];

/// Which of this keyboard's keys stand for the Mac's Command and Option.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// Alt acts as Command and the Windows key as Option, instead of the other
    /// way round.
    pub alt_is_command: bool,
}

impl Layout {
    /// What the Alt key is sent as.
    pub fn alt(self, right: bool) -> u32 {
        (if self.alt_is_command { COMMAND } else { OPTION })[usize::from(right)]
    }

    /// What the Windows key is sent as.
    pub fn windows(self, right: bool) -> u32 {
        (if self.alt_is_command { OPTION } else { COMMAND })[usize::from(right)]
    }
}

/// A modifier's name on the Mac, for the log. Only modifiers are ever named
/// there: what is typed stays out of it.
pub fn modifier_name(keysym: u32) -> Option<&'static str> {
    Some(match keysym {
        keysym::SHIFT_L | keysym::SHIFT_R => "Shift",
        keysym::CONTROL_L | keysym::CONTROL_R => "Control",
        keysym::ALT_L | keysym::ALT_R => "Command",
        keysym::META_L | keysym::META_R => "Option",
        _ => return None,
    })
}

/// The keysym for a key, or `None` for one with no meaning to send.
pub fn keysym(key: &Key, location: KeyLocation, layout: Layout) -> Option<u32> {
    let right = location == KeyLocation::Right;
    let side = |left: u32, right_hand: u32| if right { right_hand } else { left };
    let named = match key {
        Key::Character(text) => {
            let mut chars = text.chars();
            return match (chars.next(), chars.next()) {
                (Some(c), None) => keysym::for_char(c),
                _ => None,
            };
        }
        Key::Named(named) => named,
        _ => return None,
    };
    Some(match named {
        NamedKey::Space => 0x20,
        NamedKey::Enter => keysym::RETURN,
        NamedKey::Tab => keysym::TAB,
        NamedKey::Backspace => keysym::BACKSPACE,
        NamedKey::Escape => keysym::ESCAPE,
        NamedKey::Delete => keysym::DELETE,
        NamedKey::Insert => keysym::INSERT,
        NamedKey::Home => keysym::HOME,
        NamedKey::End => keysym::END,
        NamedKey::PageUp => keysym::PAGE_UP,
        NamedKey::PageDown => keysym::PAGE_DOWN,
        NamedKey::ArrowLeft => keysym::LEFT,
        NamedKey::ArrowUp => keysym::UP,
        NamedKey::ArrowRight => keysym::RIGHT,
        NamedKey::ArrowDown => keysym::DOWN,
        NamedKey::Shift => side(keysym::SHIFT_L, keysym::SHIFT_R),
        NamedKey::Control => side(keysym::CONTROL_L, keysym::CONTROL_R),
        NamedKey::Alt => layout.alt(right),
        NamedKey::Super | NamedKey::Meta => layout.windows(right),
        NamedKey::CapsLock => keysym::CAPS_LOCK,
        NamedKey::NumLock => keysym::NUM_LOCK,
        NamedKey::ScrollLock => keysym::SCROLL_LOCK,
        NamedKey::PrintScreen => keysym::PRINT,
        NamedKey::Pause => keysym::PAUSE,
        NamedKey::ContextMenu => keysym::MENU,
        NamedKey::F1 => keysym::F1,
        NamedKey::F2 => keysym::F1 + 1,
        NamedKey::F3 => keysym::F1 + 2,
        NamedKey::F4 => keysym::F1 + 3,
        NamedKey::F5 => keysym::F1 + 4,
        NamedKey::F6 => keysym::F1 + 5,
        NamedKey::F7 => keysym::F1 + 6,
        NamedKey::F8 => keysym::F1 + 7,
        NamedKey::F9 => keysym::F1 + 8,
        NamedKey::F10 => keysym::F1 + 9,
        NamedKey::F11 => keysym::F1 + 10,
        NamedKey::F12 => keysym::F1 + 11,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(key: NamedKey, location: KeyLocation, layout: Layout) -> Option<u32> {
        keysym(&Key::Named(key), location, layout)
    }

    #[test]
    fn characters_and_named_keys_map_to_their_keysyms() {
        let plain = Layout::default();
        let standard = KeyLocation::Standard;
        assert_eq!(
            keysym(&Key::Character("a".into()), standard, plain),
            Some(0x61)
        );
        assert_eq!(
            keysym(&Key::Character("A".into()), standard, plain),
            Some(0x41)
        );
        assert_eq!(
            keysym(&Key::Character("é".into()), standard, plain),
            Some(0xe9)
        );
        assert_eq!(keysym(&Key::Character("ab".into()), standard, plain), None);
        assert_eq!(named(NamedKey::Enter, standard, plain), Some(0xff0d));
        assert_eq!(named(NamedKey::Space, standard, plain), Some(0x20));
        assert_eq!(named(NamedKey::F12, standard, plain), Some(0xffc9));
        assert_eq!(
            named(NamedKey::Shift, KeyLocation::Right, plain),
            Some(0xffe2)
        );
        assert_eq!(named(NamedKey::MediaPlay, standard, plain), None);
    }

    #[test]
    fn the_windows_key_is_command_and_alt_is_option() {
        let (left, right) = (KeyLocation::Left, KeyLocation::Right);
        let plain = Layout::default();
        // A Mac takes Alt for Command and Meta for Option.
        assert_eq!(named(NamedKey::Super, left, plain), Some(keysym::ALT_L));
        assert_eq!(named(NamedKey::Super, right, plain), Some(keysym::ALT_R));
        assert_eq!(named(NamedKey::Alt, left, plain), Some(keysym::META_L));
        assert_eq!(named(NamedKey::Alt, right, plain), Some(keysym::META_R));
    }

    #[test]
    fn alt_and_the_windows_key_trade_places_on_request() {
        let left = KeyLocation::Left;
        let swapped = Layout {
            alt_is_command: true,
        };
        assert_eq!(named(NamedKey::Alt, left, swapped), Some(keysym::ALT_L));
        assert_eq!(named(NamedKey::Super, left, swapped), Some(keysym::META_L));
    }

    #[test]
    fn only_modifiers_have_names_for_the_log() {
        assert_eq!(modifier_name(keysym::ALT_R), Some("Command"));
        assert_eq!(modifier_name(keysym::META_L), Some("Option"));
        assert_eq!(modifier_name(0x61), None);
        assert_eq!(modifier_name(keysym::RETURN), None);
    }
}
