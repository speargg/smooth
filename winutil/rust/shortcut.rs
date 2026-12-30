//! Use RegisterHotKey for standard chords. A hook is required only for
//! editing or when a chord includes multiple non-modifier keys.
use super::*;
use std::cell::RefCell;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Chord {
    pub mods: u32,
    pub keys: [u32; 3],
}
impl Chord {
    fn len(self) -> usize {
        self.keys.iter().take_while(|&&v| v != 0).count()
    }
    fn subset(self, other: Self) -> bool {
        self.mods == other.mods && self.keys[..self.len()].iter().all(|k| other.keys.contains(k))
    }
    fn matches(self, s: &State) -> bool {
        self.len() != 0 && self.mods == s.mods() && self.keys[..self.len()].iter().all(|k| s.down.get(*k as usize) == Some(&true))
    }
    pub fn label(self) -> String {
        let mut names = vec![];
        for (flag, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
            if self.mods & flag != 0 {
                names.push(name.to_owned())
            }
        }
        for &k in &self.keys[..self.len()] {
            let mut buf = [0; 80];
            let mut scan = unsafe { MapVirtualKeyW(k, MAPVK_VK_TO_VSC) };
            if matches!(k as u16, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_INSERT | VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_DIVIDE) {
                scan |= 0x100
            }
            let n = unsafe { GetKeyNameTextW((scan << 16) as _, buf.as_mut_ptr(), 80) };
            names.push(if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { format!("Key {k}") })
        }
        if names.is_empty() {
            "Choose shortcut".into()
        } else {
            names.join(" + ")
        }
    }
}
#[derive(Default)]
struct State {
    owner: HWND,
    hook: HHOOK,
    menu: Chord,
    sleep: Chord,
    down: Keys,
    held: Keys,
    latched: [bool; 2],
    swallowed: u16,
    capture: Option<bool>,
    pending: bool,
    next: Chord,
}
struct Keys([bool; 256]);
impl Default for Keys {
    fn default() -> Self {
        Self([false; 256])
    }
}
impl std::ops::Deref for Keys {
    type Target = [bool; 256];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Keys {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
const GROUPS: &[(u32, &[u16])] =
    &[(MOD_CONTROL, &[VK_CONTROL, VK_LCONTROL, VK_RCONTROL]), (MOD_SHIFT, &[VK_SHIFT, VK_LSHIFT, VK_RSHIFT]), (MOD_ALT, &[VK_MENU, VK_LMENU, VK_RMENU]), (MOD_WIN, &[VK_LWIN, VK_RWIN])];
impl State {
    fn mods(&self) -> u32 {
        GROUPS.iter().filter(|(_, keys)| keys.iter().any(|k| self.down[*k as usize])).fold(0, |mask, (flag, _)| mask | flag)
    }
    fn event(&mut self, key: u16, pressed: bool) -> (bool, Option<(u32, usize)>) {
        let i = key as usize;
        let repeat = pressed && self.down[i];
        self.down[i] = pressed;
        if self.capture.is_some() {
            let pass = self.held[i] && !pressed;
            if pass {
                self.held[i] = false
            }
            let mut notify = None;
            if !self.pending {
                if pressed && key == VK_ESCAPE {
                    notify = Some((WM_APP + 165, 0))
                } else {
                    self.next.mods |= self.mods();
                    let n = self.next.len();
                    if pressed && !repeat && n < 3 && !GROUPS.iter().any(|(_, v)| v.contains(&key)) && !self.next.keys.contains(&(key as u32)) {
                        self.next.keys[n] = key.into();
                    }
                    if !pressed && n != 0 && !self.down.iter().any(|v| *v) {
                        notify = Some((WM_APP + 165, 1))
                    }
                }
                self.pending = notify.is_some();
            }
            return (!pass, notify);
        }
        for (index, (chord, msg)) in [(self.sleep, WM_APP + 168), (self.menu, WM_APP + 166)].into_iter().enumerate() {
            if chord.len() < 2 || !chord.matches(self) {
                self.latched[index] = false
            } else if pressed && !repeat && !self.latched[index] {
                self.latched[index] = true;
                self.swallowed = key;
                return (true, Some((msg, 0)));
            }
        }
        let block = self.swallowed == key;
        if block && !pressed {
            self.swallowed = 0
        }
        (block, None)
    }
    unsafe fn install(&mut self) -> bool {
        self.hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0);
        !self.hook.is_null()
    }
    unsafe fn stop(&mut self) {
        if !self.owner.is_null() {
            UnregisterHotKey(self.owner, 0x5D01);
            UnregisterHotKey(self.owner, 0x5D02);
        }
        if !self.hook.is_null() {
            UnhookWindowsHookEx(self.hook);
        }
        *self = Self::default()
    }
    unsafe fn bind(&mut self, h: HWND, menu: Chord, sleep: Chord) -> bool {
        self.stop();
        self.owner = h;
        self.menu = menu;
        self.sleep = sleep;
        if menu.len() != 0 && sleep.len() != 0 && (menu.subset(sleep) || sleep.subset(menu)) {
            return false;
        }
        for (id, chord) in [(0x5D01, menu), (0x5D02, sleep)] {
            if chord.len() == 1 && RegisterHotKey(h, id, chord.mods | MOD_NOREPEAT, chord.keys[0]) == 0 {
                self.stop();
                return false;
            }
        }
        if (menu.len() > 1 || sleep.len() > 1) && !self.install() {
            self.stop();
            return false;
        }
        true
    }
}
unsafe extern "system" fn keyboard(code: i32, msg: usize, data: isize) -> isize {
    if code == HC_ACTION as i32 {
        let e = &*(data as *const KBDLLHOOKSTRUCT);
        if e.vkCode < 256 && e.flags & LLKHF_INJECTED == 0 {
            let block = STATE.with_borrow_mut(|s| {
                let (block, notify) = s.event(e.vkCode as _, matches!(msg as u32, WM_KEYDOWN | WM_SYSKEYDOWN));
                if let Some((m, w)) = notify {
                    PostMessageW(s.owner, m, w, 0);
                }
                block
            });
            if block {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, msg, data)
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_bind(h: HWND, menu: &Chord, sleep: &Chord) -> bool {
    STATE.with_borrow_mut(|s| s.bind(h, *menu, *sleep))
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_unbind() {
    STATE.with_borrow_mut(|s| s.stop())
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_capture(h: HWND, sleep: bool) -> bool {
    STATE.with_borrow_mut(|s| {
        s.stop();
        s.owner = h;
        s.capture = Some(sleep);
        for &(_, keys) in GROUPS {
            for &k in keys {
                if !matches!(k, VK_CONTROL | VK_SHIFT | VK_MENU) && GetAsyncKeyState(k as i32) < 0 {
                    s.down[k as usize] = true;
                    s.held[k as usize] = true;
                }
            }
        }
        s.next.mods = s.mods();
        s.install()
    })
}
#[no_mangle]
pub(crate) extern "C" fn wu_capturing() -> bool {
    STATE.with_borrow(|s| s.capture.is_some())
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_finish_capture(accept: bool, menu: &mut Chord, sleep: &mut Chord, enabled: bool) -> bool {
    let (owner, error, changed) = STATE.with_borrow_mut(|s| {
        let owner = s.owner;
        let Some(is_sleep) = s.capture.take() else {
            return (owner, None, false);
        };
        let prev = (*menu, *sleep);
        let mut error = None;
        let changed = accept && s.next.len() > 0;
        if changed && is_sleep && s.next.mods.count_ones() as usize + s.next.len() > 3 {
            error = Some(w!("Choose a shortcut with up to three keys, including modifiers."));
        } else if changed {
            if is_sleep {
                *sleep = s.next
            } else {
                *menu = s.next
            }
        }
        let active = |chord| if enabled { chord } else { Chord::default() };
        if !s.bind(owner, active(*menu), *sleep) {
            (*menu, *sleep) = prev;
            s.bind(owner, active(*menu), *sleep);
            error = Some(w!("This shortcut is already in use. Choose another combination."));
        }
        (owner, error, changed && error.is_none())
    });
    if let Some(message) = error {
        MessageBoxW(owner, message, w!("WinUtil"), MB_ICONINFORMATION);
    }
    changed
}
pub(crate) fn capturing(sleep: bool) -> bool {
    STATE.with_borrow(|s| s.capture == Some(sleep))
}
#[no_mangle]
pub(crate) unsafe extern "C" fn wu_chord_label(chord: &Chord, sleep: bool, out: *mut u16, capacity: usize) -> usize {
    let text = if capturing(sleep) { "Press keys, then release...".into() } else { chord.label() };
    let mut n = 0;
    for v in text.encode_utf16().take(capacity) {
        out.add(n).write(v);
        n += 1
    }
    n
}
#[no_mangle]
pub(crate) extern "C" fn wu_shortcut_test() -> bool {
    let mut s = State { menu: Chord { mods: MOD_SHIFT, keys: [75, VK_F12 as u32, 0] }, ..Default::default() };
    s.event(VK_LSHIFT, true);
    s.event(75, true);
    let ok = s.event(VK_F12, true) == (true, Some((WM_APP + 166, 0))) && s.event(VK_F12, true) == (true, None) && s.event(VK_F12, false) == (true, None);
    s.event(75, false);
    s.event(VK_LSHIFT, false);
    s.capture = Some(false);
    s.event(VK_LCONTROL, true);
    s.event(49, true);
    s.event(49, false);
    ok && s.event(VK_LCONTROL, false) == (true, Some((WM_APP + 165, 1))) && s.next.mods == MOD_CONTROL && s.next.keys == [49, 0, 0]
}
#[test]
fn chords() {
    assert!(wu_shortcut_test());
}
