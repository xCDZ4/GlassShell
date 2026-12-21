//! Global `WH_KEYBOARD_LL` handler that turns a clean Windows-key tap into a Start Menu toggle.
//!
//! Privacy/security contract:
//! - Only `VK_LWIN`/`VK_RWIN` key transitions change state; every other key is passed through
//!   untouched and never inspected, stored or logged.
//! - A clean tap swallows both the Win key-down and key-up, so Windows never opens its native
//!   Start Menu and never keeps a stuck modifier (the old key-up-only swallow left Win pressed
//!   and turned typed search letters into Win+N/E/R shortcuts).
//! - When another key is pressed while Win is held, the handler injects Win key-down once via
//!   `SendInput` so `Win+<key>` combinations keep working; the real Win key-up then passes
//!   through. Injected events are ignored by the state machine.
//! - The callback does no I/O and only posts one asynchronous message to the target window.

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, VK_LWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const VK_RWIN_U32: u32 = 0x5C;

/// Decision for a single low-level keyboard event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinKeyDecision {
    /// Forward the event to the next hook / applications.
    Pass,
    /// Consume the event so Windows never sees a clean Win tap.
    Swallow,
    /// A combo started while Win was held: inject Win key-down, then forward this key.
    InjectWinDownAndPass,
    /// Report the clean Win tap to the target window (the key-up is swallowed).
    Tap,
}

/// Pure state machine detecting a clean Win-key tap while letting every combination pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct WinKeyTapTracker {
    enabled: bool,
    win_down: bool,
    combo: bool,
}

impl WinKeyTapTracker {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.win_down = false;
            self.combo = false;
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn on_key(&mut self, vk: u32, is_down: bool, injected: bool) -> WinKeyDecision {
        if injected || !self.enabled {
            return WinKeyDecision::Pass;
        }
        let is_win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN_U32;
        if is_down {
            if is_win {
                if !self.win_down {
                    self.win_down = true;
                    self.combo = false;
                }
                return WinKeyDecision::Swallow;
            }
            if self.win_down && !self.combo {
                self.combo = true;
                return WinKeyDecision::InjectWinDownAndPass;
            }
            return WinKeyDecision::Pass;
        }
        // Key-up
        if is_win && self.win_down {
            self.win_down = false;
            let clean_tap = !self.combo;
            self.combo = false;
            if clean_tap {
                return WinKeyDecision::Tap;
            }
        }
        WinKeyDecision::Pass
    }
}

unsafe fn inject_win_down() {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_LWIN,
                ..Default::default()
            },
        },
    };
    let _ = SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
}

thread_local! {
    static WIN_KEY_TRACKER: RefCell<WinKeyTapTracker> = const { RefCell::new(WinKeyTapTracker {
        enabled: false,
        win_down: false,
        combo: false,
    }) };
}

static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static HOOK_ENABLED: AtomicBool = AtomicBool::new(false);
static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static TARGET_MSG: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn win_key_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let swallow = catch_unwind(AssertUnwindSafe(|| -> bool {
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if !is_down && !is_up {
                return false;
            }
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let injected = (kb.flags.0 & LLKHF_INJECTED.0) != 0;
            let decision = WIN_KEY_TRACKER
                .try_with(|cell| {
                    cell.try_borrow_mut()
                        .map(|mut tracker| tracker.on_key(kb.vkCode, is_down, injected))
                        .unwrap_or(WinKeyDecision::Pass)
                })
                .unwrap_or(WinKeyDecision::Pass);
            match decision {
                WinKeyDecision::Swallow => true,
                WinKeyDecision::Tap => {
                    let target = TARGET_HWND.load(Ordering::Acquire);
                    let target_msg = TARGET_MSG.load(Ordering::Acquire);
                    if target != 0 && target_msg != 0 {
                        let _ = PostMessageW(
                            HWND(target as *mut core::ffi::c_void),
                            target_msg,
                            WPARAM(1),
                            LPARAM(0),
                        );
                    }
                    true
                }
                WinKeyDecision::InjectWinDownAndPass => {
                    inject_win_down();
                    false
                }
                WinKeyDecision::Pass => false,
            }
        }))
        .unwrap_or(false);
        if swallow {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Installs the low-level keyboard hook if not already active and enables tap tracking.
pub fn install_win_key_hook() -> bool {
    WIN_KEY_TRACKER.with(|cell| {
        if let Ok(mut tracker) = cell.try_borrow_mut() {
            tracker.set_enabled(true);
        }
    });
    if HOOK_HANDLE.load(Ordering::Acquire) != 0 {
        HOOK_ENABLED.store(true, Ordering::Release);
        return true;
    }
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(win_key_ll_proc), None, 0) };
    match hook {
        Ok(h) => {
            HOOK_HANDLE.store(h.0 as isize, Ordering::Release);
            HOOK_ENABLED.store(true, Ordering::Release);
            true
        }
        Err(_) => {
            WIN_KEY_TRACKER.with(|cell| {
                if let Ok(mut tracker) = cell.try_borrow_mut() {
                    tracker.set_enabled(false);
                }
            });
            HOOK_ENABLED.store(false, Ordering::Release);
            false
        }
    }
}

/// Uninstalls the hook and disables tap tracking.
pub fn shutdown_win_key_hook() {
    HOOK_ENABLED.store(false, Ordering::Release);
    WIN_KEY_TRACKER.with(|cell| {
        if let Ok(mut tracker) = cell.try_borrow_mut() {
            tracker.set_enabled(false);
        }
    });
    let raw = HOOK_HANDLE.swap(0, Ordering::AcqRel);
    if raw != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(raw as *mut core::ffi::c_void));
        }
    }
}

/// Enables or disables Win-key tap interception (installing/uninstalling the hook as needed).
pub fn set_win_key_hook_enabled(enabled: bool) -> bool {
    if enabled {
        install_win_key_hook()
    } else {
        shutdown_win_key_hook();
        true
    }
}

pub fn is_win_key_hook_active() -> bool {
    HOOK_HANDLE.load(Ordering::Acquire) != 0 && HOOK_ENABLED.load(Ordering::Acquire)
}

/// Registers the window + message posted asynchronously when a clean Win tap is detected.
pub fn set_win_key_hook_target(hwnd: isize, msg: u32) {
    TARGET_HWND.store(hwnd, Ordering::Release);
    TARGET_MSG.store(msg, Ordering::Release);
}

/// Returns the currently registered `(hwnd, msg)` target for Win-key taps.
pub fn win_key_hook_target() -> (isize, u32) {
    (
        TARGET_HWND.load(Ordering::Acquire),
        TARGET_MSG.load(Ordering::Acquire),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: u32 = 0x45;
    const SHIFT: u32 = 0xA0;

    fn tracker() -> WinKeyTapTracker {
        let mut t = WinKeyTapTracker::default();
        t.set_enabled(true);
        t
    }

    #[test]
    fn clean_win_tap_is_swallowed_and_reported() {
        let mut t = tracker();
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, true, false),
            WinKeyDecision::Swallow
        );
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Tap
        );
        // Right Win behaves identically and is independent afterwards.
        assert_eq!(t.on_key(VK_RWIN_U32, true, false), WinKeyDecision::Swallow);
        assert_eq!(t.on_key(VK_RWIN_U32, false, false), WinKeyDecision::Tap);
    }

    #[test]
    fn win_combinations_inject_win_and_pass_through() {
        let mut t = tracker();
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, true, false),
            WinKeyDecision::Swallow
        );
        assert_eq!(
            t.on_key(E, true, false),
            WinKeyDecision::InjectWinDownAndPass
        );
        // The injected Win key-down is ignored by the tracker and forwarded to Windows.
        assert_eq!(t.on_key(VK_LWIN.0 as u32, true, true), WinKeyDecision::Pass);
        assert_eq!(t.on_key(E, false, false), WinKeyDecision::Pass);
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Pass
        );
        // Modifier combos (Win+Shift+S) also inject Win once on the first other key.
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, true, false),
            WinKeyDecision::Swallow
        );
        assert_eq!(
            t.on_key(SHIFT, true, false),
            WinKeyDecision::InjectWinDownAndPass
        );
        assert_eq!(t.on_key(SHIFT, false, false), WinKeyDecision::Pass);
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Pass
        );
        // Next clean tap still works after a combination.
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, true, false),
            WinKeyDecision::Swallow
        );
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Tap
        );
    }

    #[test]
    fn disabled_injected_and_repeat_events_are_safe() {
        let mut t = WinKeyTapTracker::default();
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Pass
        );

        let mut t = tracker();
        assert_eq!(t.on_key(VK_LWIN.0 as u32, true, true), WinKeyDecision::Pass);
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, true),
            WinKeyDecision::Pass
        );
        // Auto-repeat keydowns must not clear the tap state.
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, true, false),
            WinKeyDecision::Swallow
        );
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, true, false),
            WinKeyDecision::Swallow
        );
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Tap
        );
        // Disabled tracker ignores modifier events.
        assert_eq!(
            WinKeyTapTracker::default().on_key(E, true, false),
            WinKeyDecision::Pass
        );

        t.set_enabled(false);
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Pass
        );
        assert_eq!(t.on_key(E, true, false), WinKeyDecision::Pass);
        assert_eq!(t.on_key(E, false, false), WinKeyDecision::Pass);
        assert_eq!(
            t.on_key(VK_LWIN.0 as u32, false, false),
            WinKeyDecision::Pass
        );
    }
}
