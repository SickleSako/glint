use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering::Relaxed};
use windows::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};
pub const TRIGGER: u32 = WM_APP + 1;
pub const PRINT_ID: i32 = 121;
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MODS: AtomicU8 = AtomicU8::new(0);
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: HC_ACTION supplies a live KBDLLHOOKSTRUCT. Never retain the pointer or consume a release.
    unsafe {
        if code == HC_ACTION as i32 {
            let key = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if !key.flags.contains(LLKHF_INJECTED) {
                let vk = VIRTUAL_KEY(key.vkCode as u16);
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let bit = match vk {
                    VK_LWIN => 1,
                    VK_RWIN => 2,
                    VK_LSHIFT | VK_SHIFT => 4,
                    VK_RSHIFT => 8,
                    VK_S => 16,
                    _ => 0,
                };
                let old = if down {
                    MODS.fetch_or(bit, Relaxed)
                } else {
                    // Releasing Win or Shift also clears the S repeat latch so missed S keyups never stick.
                    let clear = if bit & 15 != 0 { bit | 16 } else { bit };
                    MODS.fetch_and(!clear, Relaxed)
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
                            let _ = PostMessageW(
                                Some(HWND(WINDOW.load(Relaxed) as _)),
                                TRIGGER,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        return LRESULT(1);
                    }
                    // Clear S repeat latch when S is pressed without Win+Shift.
                    MODS.fetch_and(!16, Relaxed);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}
pub struct Hotkeys {
    hwnd: HWND,
    hook: Option<HHOOK>,
    print: bool,
}
impl Hotkeys {
    pub fn new(hwnd: HWND) -> Self {
        WINDOW.store(hwnd.0 as isize, Relaxed);
        Self {
            hwnd,
            hook: None,
            print: false,
        }
    }
    pub fn override_key(&mut self, on: bool) -> Result<()> {
        // SAFETY: The callback lives in this process for the lifetime of the hook and is removed on Drop.
        unsafe {
            if on && self.hook.is_none() {
                let mut initial = 0;
                for (key, bit) in [(VK_LWIN, 1), (VK_RWIN, 2), (VK_LSHIFT, 4), (VK_RSHIFT, 8)] {
                    if GetAsyncKeyState(key.0 as i32) < 0 {
                        initial |= bit
                    }
                }
                MODS.store(initial, Relaxed);
                self.hook = Some(SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(hook),
                    Some(GetModuleHandleW(None)?.into()),
                    0,
                )?)
            } else if !on && let Some(h) = self.hook {
                UnhookWindowsHookEx(h)?;
                self.hook = None
            }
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
        let _ = self.override_key(false);
        let _ = self.print_screen(false);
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
