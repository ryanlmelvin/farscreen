// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The Windows half of key capture: a low-level keyboard hook that asks
//! [`Capture`] about each key and keeps from Windows the ones it takes.
//!
//! Windows calls the hook, on the thread that installed it, for every key on
//! the system before anything else sees it. That thread must be running a
//! message loop, which the window's thread is. A key the hook takes never
//! reaches the window in the ordinary way, so it is queued here and the
//! window's thread is woken to collect it.
//!
//! Nothing in this file can be run where the project is developed. It has to
//! be right by reading, and stays as small as it can be for that.

use std::collections::VecDeque;
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::capture::Capture;
use crate::keys::Layout;

struct State {
    /// The viewer's window, as the number Windows knows it by.
    window: isize,
    capture: Capture,
    /// Keys taken and not yet collected: the virtual-key code, and whether it
    /// went down.
    taken: VecDeque<(u32, bool)>,
    wake: Box<dyn Fn() + Send>,
}

/// One viewer, one hook: the hook procedure has nowhere else to find its state.
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The installed hook. Dropping it removes it.
pub struct Hook(isize);

/// Starts taking keys for the window `window` (its HWND). `wake` is called,
/// on the window's own thread, each time a key has been queued.
pub fn install(
    window: isize,
    layout: Layout,
    wake: impl Fn() + Send + 'static,
) -> Result<Hook, String> {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State {
        window,
        capture: Capture::new(layout),
        taken: VecDeque::new(),
        wake: Box::new(wake),
    });
    // SAFETY: `on_key` is a hook procedure of the type WH_KEYBOARD_LL takes, and
    // lives as long as the program. A null name asks for this program's own
    // module, which a low-level hook is registered under.
    let hook = unsafe {
        SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(on_key),
            GetModuleHandleW(std::ptr::null()),
            0,
        )
    };
    if hook.is_null() {
        let error = std::io::Error::last_os_error();
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return Err(error.to_string());
    }
    Ok(Hook(hook as isize))
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: the handle came from SetWindowsHookExW and is removed once.
        unsafe { UnhookWindowsHookEx(self.0 as HHOOK) };
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// The keys taken since the last call, oldest first.
pub fn collect() -> Vec<(u32, bool)> {
    match STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        Some(state) => state.taken.drain(..).collect(),
        None => Vec::new(),
    }
}

/// The viewer has let go of every key: forget the ones taken and still down.
pub fn clear() {
    if let Some(state) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        state.capture.clear();
    }
}

/// Whether the viewer takes this key. Never blocks: Windows drops a hook that
/// is slow to answer, and a key let through is the safe mistake.
fn take(vk: u32, down: bool) -> bool {
    let Ok(mut guard) = STATE.try_lock() else {
        return false;
    };
    let Some(state) = guard.as_mut() else {
        return false;
    };
    // SAFETY: GetForegroundWindow takes no arguments and only reads.
    let focused = unsafe { GetForegroundWindow() } as isize == state.window;
    if !state.capture.key(vk, down, focused) {
        return false;
    }
    state.taken.push_back((vk, down));
    (state.wake)();
    true
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with HC_ACTION, Windows passes a pointer to a KBDLLHOOKSTRUCT
        // that is valid for the length of this call.
        let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let down = wparam == WM_KEYDOWN as WPARAM || wparam == WM_SYSKEYDOWN as WPARAM;
        if take(event.vkCode, down) {
            // Anything but zero: the key stops here.
            return 1;
        }
    }
    // SAFETY: passing the event on unchanged, as every hook must. The first
    // argument has been ignored since Windows NT.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}
