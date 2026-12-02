// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! Which keys the viewer takes from Windows before Windows acts on them.
//!
//! Windows keeps some keys for itself: the Windows key opens the Start menu and
//! starts dozens of shortcuts, Alt+Tab switches windows. A Mac's Command key is
//! one of those keys, so while the viewer has the focus it has to get to them
//! first. This module is the deciding, which runs anywhere and is tested here;
//! `winkeys` is the hook that asks it, which only Windows has.
//!
//! The rule: the key that stands for Command is the viewer's, with everything
//! pressed under it. The Windows key is always taken, whichever Mac key it
//! stands for, since on its own it would open the Start menu. When Alt stands
//! for Command, the keys Windows would act on under Alt (Tab, Esc, Space) are
//! taken too. When it does not, Alt+Tab stays with Windows, which leaves a way
//! out of the viewer by keyboard.
#![cfg_attr(not(windows), allow(dead_code))]

use farscreen_rfb::keysym;

use crate::keys::Layout;

/// Windows' virtual-key codes for the keys this module knows.
pub mod vk {
    pub const TAB: u32 = 0x09;
    pub const MENU: u32 = 0x12;
    pub const ESCAPE: u32 = 0x1b;
    pub const SPACE: u32 = 0x20;
    pub const LWIN: u32 = 0x5b;
    pub const RWIN: u32 = 0x5c;
    pub const LMENU: u32 = 0xa4;
    pub const RMENU: u32 = 0xa5;
}

/// Decides, key by key, what the viewer takes.
pub struct Capture {
    layout: Layout,
    /// Whether the left and right Alt keys are held.
    alt: [bool; 2],
    /// The keys taken on their way down, so each is taken on its way up too.
    taken: Vec<u32>,
}

impl Capture {
    pub fn new(layout: Layout) -> Self {
        Self {
            layout,
            alt: [false; 2],
            taken: Vec::new(),
        }
    }

    /// Told of every key event on the system, wherever the focus is. Returns
    /// whether the viewer takes this one, so that Windows never sees it.
    pub fn key(&mut self, vk: u32, down: bool, focused: bool) -> bool {
        // Alt itself is never taken: it reaches the viewer in the ordinary way.
        match vk {
            vk::LMENU | vk::MENU => {
                self.alt[0] = down;
                return false;
            }
            vk::RMENU => {
                self.alt[1] = down;
                return false;
            }
            _ => {}
        }
        if !down {
            // A key Windows never saw go down must not be seen coming up,
            // whatever has happened to the focus or to Alt in between.
            let was_taken = self.taken.contains(&vk);
            self.taken.retain(|&taken| taken != vk);
            return was_taken;
        }
        let under_alt = self.layout.alt_is_command
            && self.alt.contains(&true)
            && matches!(vk, vk::TAB | vk::ESCAPE | vk::SPACE);
        let take = focused && (matches!(vk, vk::LWIN | vk::RWIN) || under_alt);
        if take && !self.taken.contains(&vk) {
            self.taken.push(vk);
        }
        take
    }

    /// Forgets the keys taken and still down: the viewer has let go of them.
    pub fn clear(&mut self) {
        self.taken.clear();
    }
}

/// The keysym a taken key is sent to the Mac as.
pub fn keysym_for(vk: u32, layout: Layout) -> Option<u32> {
    Some(match vk {
        vk::LWIN => layout.windows(false),
        vk::RWIN => layout.windows(true),
        vk::TAB => keysym::TAB,
        vk::ESCAPE => keysym::ESCAPE,
        vk::SPACE => 0x20,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: u32 = 0x43;
    const WINDOWS_IS_COMMAND: Layout = Layout {
        alt_is_command: false,
    };
    const ALT_IS_COMMAND: Layout = Layout {
        alt_is_command: true,
    };

    #[test]
    fn the_windows_key_is_taken_and_what_is_pressed_under_it_is_not() {
        let mut capture = Capture::new(WINDOWS_IS_COMMAND);
        assert!(capture.key(vk::LWIN, true, true));
        // The letter arrives as an ordinary key: Windows does not know its
        // own key is down, so it starts no shortcut.
        assert!(!capture.key(C, true, true));
        assert!(!capture.key(C, false, true));
        assert!(capture.key(vk::LWIN, false, true));
        assert!(capture.key(vk::RWIN, true, true));
        assert!(capture.key(vk::RWIN, false, true));
    }

    #[test]
    fn nothing_is_taken_without_the_focus() {
        let mut capture = Capture::new(ALT_IS_COMMAND);
        assert!(!capture.key(vk::LWIN, true, false));
        assert!(!capture.key(vk::LWIN, false, false));
        assert!(!capture.key(vk::LMENU, true, false));
        assert!(!capture.key(vk::TAB, true, false));
    }

    #[test]
    fn a_key_taken_going_down_is_taken_coming_up_whatever_happened_since() {
        // The focus went elsewhere while the key was held.
        let mut capture = Capture::new(WINDOWS_IS_COMMAND);
        assert!(capture.key(vk::LWIN, true, true));
        assert!(capture.key(vk::LWIN, false, false));
        // And only once.
        assert!(!capture.key(vk::LWIN, false, false));

        // Alt was let go before Tab.
        let mut capture = Capture::new(ALT_IS_COMMAND);
        capture.key(vk::LMENU, true, true);
        assert!(capture.key(vk::TAB, true, true));
        capture.key(vk::LMENU, false, true);
        assert!(capture.key(vk::TAB, false, true));
    }

    #[test]
    fn a_key_held_down_repeats_and_is_taken_each_time() {
        let mut capture = Capture::new(WINDOWS_IS_COMMAND);
        assert!(capture.key(vk::LWIN, true, true));
        assert!(capture.key(vk::LWIN, true, true));
        assert!(capture.key(vk::LWIN, false, true));
        assert!(!capture.key(vk::LWIN, false, true));
    }

    #[test]
    fn alt_tab_stays_with_windows_unless_alt_is_command() {
        let mut capture = Capture::new(WINDOWS_IS_COMMAND);
        assert!(!capture.key(vk::LMENU, true, true));
        assert!(!capture.key(vk::TAB, true, true));
        assert!(!capture.key(vk::SPACE, true, true));

        let mut capture = Capture::new(ALT_IS_COMMAND);
        assert!(!capture.key(vk::RMENU, true, true), "Alt itself passes");
        assert!(capture.key(vk::TAB, true, true));
        assert!(capture.key(vk::TAB, false, true));
        assert!(capture.key(vk::SPACE, true, true));
        assert!(capture.key(vk::ESCAPE, true, true));
        assert!(!capture.key(C, true, true), "letters arrive anyway");
    }

    #[test]
    fn tab_alone_is_never_taken() {
        let mut capture = Capture::new(ALT_IS_COMMAND);
        assert!(!capture.key(vk::TAB, true, true));
        capture.key(vk::LMENU, true, true);
        capture.key(vk::LMENU, false, true);
        assert!(!capture.key(vk::TAB, true, true));
    }

    #[test]
    fn letting_go_forgets_the_keys_that_were_down() {
        let mut capture = Capture::new(WINDOWS_IS_COMMAND);
        assert!(capture.key(vk::LWIN, true, true));
        capture.clear();
        // Its release now goes to Windows, which ignores a release with no press.
        assert!(!capture.key(vk::LWIN, false, false));
    }

    #[test]
    fn taken_keys_are_sent_as_the_mac_keys_they_stand_for() {
        assert_eq!(
            keysym_for(vk::LWIN, WINDOWS_IS_COMMAND),
            Some(keysym::ALT_L)
        );
        assert_eq!(
            keysym_for(vk::RWIN, WINDOWS_IS_COMMAND),
            Some(keysym::ALT_R)
        );
        assert_eq!(keysym_for(vk::LWIN, ALT_IS_COMMAND), Some(keysym::META_L));
        assert_eq!(keysym_for(vk::TAB, ALT_IS_COMMAND), Some(keysym::TAB));
        assert_eq!(keysym_for(vk::SPACE, ALT_IS_COMMAND), Some(0x20));
        assert_eq!(keysym_for(C, ALT_IS_COMMAND), None);
    }
}
