// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! From a key on this keyboard to the keysym sent to the Mac.

use farscreen_rfb::keysym;
use winit::keyboard::{Key, KeyLocation, NamedKey};

/// Which of this keyboard's keys stand for the Mac's Command and Option.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// Alt acts as Command and the Windows key as Option, instead of the other
    /// way round.
    pub alt_is_command: bool,
}

/// The keysym for a key, or `None` for one with no meaning to send.
///
/// Which keysyms a Mac takes for Command and Option is not written down
/// anywhere this project can cite. This sends Super for Command and Alt for
/// Option, and it has not yet met a real Mac.
pub fn keysym(key: &Key, location: KeyLocation, layout: Layout) -> Option<u32> {
    let right = location == KeyLocation::Right;
    let side = |left: u32, right_hand: u32| if right { right_hand } else { left };
    let command = side(keysym::SUPER_L, keysym::SUPER_R);
    let option = side(keysym::ALT_L, keysym::ALT_R);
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
        NamedKey::Alt if layout.alt_is_command => command,
        NamedKey::Alt => option,
        NamedKey::Super | NamedKey::Meta if layout.alt_is_command => option,
        NamedKey::Super | NamedKey::Meta => command,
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
    fn alt_and_the_windows_key_trade_places_on_request() {
        let (left, right) = (KeyLocation::Left, KeyLocation::Right);
        let plain = Layout::default();
        assert_eq!(named(NamedKey::Alt, left, plain), Some(keysym::ALT_L));
        assert_eq!(named(NamedKey::Super, right, plain), Some(keysym::SUPER_R));
        let swapped = Layout {
            alt_is_command: true,
        };
        assert_eq!(named(NamedKey::Alt, left, swapped), Some(keysym::SUPER_L));
        assert_eq!(named(NamedKey::Super, left, swapped), Some(keysym::ALT_L));
    }
}
