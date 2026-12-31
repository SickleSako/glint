use std::{
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateMutexW, GetCurrentThreadId},
        },
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

pub const TRIGGER: u32 = WM_APP + 1;
pub const CANCEL_OVERLAY: u32 = WM_APP + 14;
pub const PRINT_ID: i32 = 121;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MODS: AtomicU8 = AtomicU8::new(0);
static OVERLAY_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_overlay_active(active: bool) {
    OVERLAY_ACTIVE.store(active, Ordering::Release);
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: HC_ACTION supplies a live KBDLLHOOKSTRUCT. Never retain the pointer or consume a release.
    // Runs on a dedicated hook-only thread so UI work or modal menus can never stall keyboard input.
    unsafe {
        if code == HC_ACTION as i32 {
            let key = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if !key.flags.contains(LLKHF_INJECTED) {
                let vk = VIRTUAL_KEY(key.vkCode as u16);
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);

                // Unblockable Escape kill-switch whenever the fullscreen capture overlay is open,
                // guaranteeing the user can always dismiss even if focus was lost or stolen.
                if vk == VK_ESCAPE && down && OVERLAY_ACTIVE.load(Ordering::Acquire) {
                    let target = WINDOW.load(Ordering::Acquire);
                    if target != 0 {
                        let _ = PostMessageW(
                            Some(HWND(target as _)),
                            CANCEL_OVERLAY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    return LRESULT(1);
                }

                let bit = match vk {
                    VK_LWIN => 1,
                    VK_RWIN => 2,
                    VK_LSHIFT | VK_SHIFT => 4,
                    VK_RSHIFT => 8,
                    VK_S => 16,
                    _ => 0,
                };
                let old = if down {
                    MODS.fetch_or(bit, Ordering::Relaxed)
                } else {
                    // Releasing Win or Shift also clears the S repeat latch so missed S keyups never stick.
                    let clear = if bit & 15 != 0 { bit | 16 } else { bit };
                    MODS.fetch_and(!clear, Ordering::Relaxed)
                };
                if vk == VK_S && down {
                    let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
                    let win = held(VK_LWIN) || held(VK_RWIN);
                    let shift = held(VK_SHIFT) || held(VK_LSHIFT) || held(VK_RSHIFT);
                    if win && shift && !held(VK_CONTROL) && !held(VK_MENU) {
                        if old & 16 == 0 {
                            let input = INPUT {
                                r#type: INPUT_KEYBOARD,
                                Anonymous: INPUT_0 {
                                    ki: KEYBDINPUT {
                                        wVk: VK_NONAME,
                                        dwFlags: KEYEVENTF_KEYUP,
                                        ..Default::default()
                                    },
                                },
                            };
                            SendInput(&[input], size_of::<INPUT>() as i32);
                            let target = WINDOW.load(Ordering::Acquire);
                            if target != 0 {
                                let _ = PostMessageW(
                                    Some(HWND(target as _)),
                                    TRIGGER,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                        return LRESULT(1);
                    }
                    // Clear S repeat latch when S is pressed without Win+Shift.
                    MODS.fetch_and(!16, Ordering::Relaxed);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

struct HookThread {
    tid: u32,
    join: Option<JoinHandle<()>>,
}

impl HookThread {
    fn start() -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Result<u32>>(1);
        let join = thread::Builder::new()
            .name("glint-kbd-hook".into())
            .spawn(move || {
                // SAFETY: Dedicated thread owns both the message queue and the WH_KEYBOARD_LL hook.
                unsafe {
                    // Force creation of this thread's message queue before publishing our thread ID.
                    let mut msg = MSG::default();
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

                    let mut initial = 0;
                    for (key, bit) in [(VK_LWIN, 1), (VK_RWIN, 2), (VK_LSHIFT, 4), (VK_RSHIFT, 8)] {
                        if GetAsyncKeyState(key.0 as i32) < 0 {
                            initial |= bit
                        }
                    }
                    MODS.store(initial, Ordering::Relaxed);

                    let module = match GetModuleHandleW(None) {
                        Ok(m) => m,
                        Err(e) => {
                            let _ = tx.send(Err(e));
                            return;
                        }
                    };
                    let h =
                        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(module.into()), 0)
                        {
                            Ok(h) => h,
                            Err(e) => {
                                let _ = tx.send(Err(e));
                                return;
                            }
                        };

                    let tid = GetCurrentThreadId();
                    if tx.send(Ok(tid)).is_err() {
                        let _ = UnhookWindowsHookEx(h);
                        return;
                    }

                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(h);
                }
            })
            .map_err(|_| windows::core::Error::from_hresult(E_FAIL))?;

        match rx.recv() {
            Ok(Ok(tid)) => Ok(Self {
                tid,
                join: Some(join),
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = join.join();
                Err(windows::core::Error::from_hresult(E_FAIL))
            }
        }
    }
}

impl Drop for HookThread {
    fn drop(&mut self) {
        // SAFETY: The thread created its message queue before publishing `tid`.
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

pub struct Hotkeys {
    hwnd: HWND,
    hook: Option<HookThread>,
    print: bool,
}
impl Hotkeys {
    pub fn new(hwnd: HWND) -> Self {
        WINDOW.store(hwnd.0 as isize, Ordering::Release);
        Self {
            hwnd,
            hook: None,
            print: false,
        }
    }
    pub fn override_key(&mut self, on: bool) -> Result<()> {
        if on && self.hook.is_none() {
            self.hook = Some(HookThread::start()?);
        } else if !on {
            self.hook = None;
        }
        Ok(())
    }
    pub fn print_screen(&mut self, on: bool) -> Result<()> {
        // SAFETY: Registration and removal run on the owning HWND thread.
        unsafe {
            if on && !self.print {
                RegisterHotKey(
                    Some(self.hwnd),
                    PRINT_ID,
                    MOD_NOREPEAT,
                    VK_SNAPSHOT.0 as u32,
                )?
            } else if !on && self.print {
                UnregisterHotKey(Some(self.hwnd), PRINT_ID)?
            }
        }
        self.print = on;
        Ok(())
    }
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        set_overlay_active(false);
        let _ = self.override_key(false);
        let _ = self.print_screen(false);
        WINDOW.store(0, Ordering::Release);
    }
}

pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire() -> Result<Option<Self>> {
        // SAFETY: GetLastError is read immediately. The handle is owned exactly once.
        unsafe {
            let mutex = CreateMutexW(None, false, w!("Local\\GlintScreenshotAppMutex"))?;
            let instance = Self(mutex);
            if GetLastError() == ERROR_ALREADY_EXISTS {
                for _ in 0..30 {
                    if let Ok(hwnd) = FindWindowW(w!("Glint.Host"), None) {
                        PostMessageW(Some(hwnd), TRIGGER, WPARAM(0), LPARAM(0))?;
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                return Ok(None);
            }
            Ok(Some(instance))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: Sole owner of the mutex handle.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedicated_hook_thread_starts_toggles_and_stops_cleanly() {
        let mut keys = Hotkeys::new(HWND::default());
        keys.override_key(true).expect("install hook thread");
        set_overlay_active(true);
        assert!(OVERLAY_ACTIVE.load(Ordering::Acquire));
        keys.override_key(false).expect("remove hook thread");
        keys.override_key(true).expect("reinstall hook thread");
        drop(keys);
        assert!(!OVERLAY_ACTIVE.load(Ordering::Acquire));
    }
}
