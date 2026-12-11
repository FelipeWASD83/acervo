//! One-line text fields: caret, selection, the keys of an input (arrows, Home/End, Backspace, Delete, Ctrl+A/C/X/V,
//! Enter, Tab) and the clipboard.

use crate::app::{App, Fid, Field, A};
use std::time::{Duration, Instant};
use win::Win32::Foundation::{HANDLE, HGLOBAL};
use win::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use win::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

impl Field {
    fn sel(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    fn selected(&self) -> String {
        let (a, b) = self.sel();
        self.text.chars().skip(a).take(b - a).collect()
    }
    /// Replaces the selection with `s` (cut to the field's maximum).
    fn insert(&mut self, s: &str) {
        let (a, b) = self.sel();
        let mut c = chars(&self.text);
        let room = self.max.saturating_sub(c.len() - (b - a));
        let ins: Vec<char> = s.chars().filter(|c| !c.is_control()).take(room).collect();
        c.splice(a..b, ins.iter().copied());
        self.text = c.into_iter().collect();
        self.caret = a + ins.len();
        self.anchor = self.caret;
    }
    fn len(&self) -> usize {
        self.text.chars().count()
    }
    fn word_left(&self, from: usize) -> usize {
        let c = chars(&self.text);
        let mut i = from;
        while i > 0 && c[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !c[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }
    fn word_right(&self, from: usize) -> usize {
        let c = chars(&self.text);
        let mut i = from;
        while i < c.len() && !c[i].is_whitespace() {
            i += 1;
        }
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        i
    }
}

pub fn clipboard_get() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let out = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        out
    }
}

pub fn clipboard_set(s: &str) {
    let w: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(g.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

impl App {
    fn mark_field(&mut self, f: Fid) {
        match f {
            Fid::Search | Fid::Key => self.dirty.page = true,
            _ => self.dirty.sheet = true,
        }
    }

    pub fn focus_field(&mut self, f: Fid) {
        if let Some(old) = self.focus {
            self.mark_field(old);
        }
        self.focus = Some(f);
        self.caret_on = true;
        crate::win::set_timer(crate::win::TIMER_CARET, 530);
        self.mark_field(f);
    }

    /// A press inside a field, `x` from the left of its box: the caret goes to the nearest char.
    pub fn field_click(&mut self, f: Fid, x: f32) {
        let Some((pad, w, t)) = self.field_geo.get(&f).cloned() else { return };
        let Some(field) = self.fields.get(&f).cloned() else { return };
        let i = crate::widgets::index_at(&self.g, &field, &t, x - pad, w);
        let shift = unsafe { win::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) } < 0;
        if let Some(fl) = self.fields.get_mut(&f) {
            fl.caret = i;
            if !shift {
                fl.anchor = i;
            }
        }
        self.caret_on = true;
        self.mark_field(f);
    }

    /// A double click selects the word under the mouse (or everything in a password field).
    pub fn double_click(&mut self, x: f32, y: f32) {
        let Some((A::Field(f), _, _)) = self.hit_at(x, y) else { return };
        let Some(fl) = self.fields.get_mut(&f) else { return };
        if fl.password {
            fl.anchor = 0;
            fl.caret = fl.len();
        } else {
            let c = chars(&fl.text);
            let at = fl.caret.min(c.len());
            let mut a = at;
            while a > 0 && !c[a - 1].is_whitespace() {
                a -= 1;
            }
            let mut b = at;
            while b < c.len() && !c[b].is_whitespace() {
                b += 1;
            }
            fl.anchor = a;
            fl.caret = b;
        }
        self.mark_field(f);
    }

    fn field_changed(&mut self, f: Fid) {
        self.caret_on = true;
        self.mark_field(f);
        match f {
            Fid::Search => {
                self.search_at = Some(Instant::now() + Duration::from_millis(60));
                crate::win::set_timer(crate::win::TIMER_TOAST, 30);
            }
            // the title of the edit sheet follows the name while it has no game yet
            Fid::ManualName => self.dirty.sheet = true,
            _ => {}
        }
    }

    /// Keys while a field has the focus; true when the key was used.
    pub fn field_key(&mut self, f: Fid, vk: u32, ctrl: bool, shift: bool) -> bool {
        let Some(fl) = self.fields.get_mut(&f) else { return false };
        let n = fl.len();
        let mut changed = false;
        let mut moved = true;
        match vk {
            0x25 => {
                // left
                let to = if ctrl { fl.word_left(fl.caret) } else if !shift && fl.caret != fl.anchor { fl.caret.min(fl.anchor) } else { fl.caret.saturating_sub(1) };
                fl.caret = to;
                if !shift {
                    fl.anchor = to;
                }
            }
            0x27 => {
                let to = if ctrl { fl.word_right(fl.caret) } else if !shift && fl.caret != fl.anchor { fl.caret.max(fl.anchor) } else { (fl.caret + 1).min(n) };
                fl.caret = to;
                if !shift {
                    fl.anchor = to;
                }
            }
            0x24 => {
                fl.caret = 0;
                if !shift {
                    fl.anchor = 0;
                }
            }
            0x23 => {
                fl.caret = n;
                if !shift {
                    fl.anchor = n;
                }
            }
            0x08 => {
                if fl.caret == fl.anchor {
                    fl.anchor = if ctrl { fl.word_left(fl.caret) } else { fl.caret.saturating_sub(1) };
                }
                fl.insert("");
                changed = true;
            }
            0x2E => {
                if fl.caret == fl.anchor {
                    fl.anchor = if ctrl { fl.word_right(fl.caret) } else { (fl.caret + 1).min(n) };
                }
                fl.insert("");
                changed = true;
            }
            0x41 if ctrl => {
                fl.anchor = 0;
                fl.caret = n;
            }
            0x43 if ctrl => {
                if !fl.password {
                    clipboard_set(&fl.selected());
                }
                moved = false;
            }
            0x58 if ctrl => {
                if !fl.password {
                    clipboard_set(&fl.selected());
                }
                fl.insert("");
                changed = true;
            }
            0x56 if ctrl => {
                let s = clipboard_get().unwrap_or_default().replace(['\r', '\n', '\t'], " ");
                if let Some(fl) = self.fields.get_mut(&f) {
                    fl.insert(&s);
                }
                changed = true;
            }
            0x0D => {
                let a = match f {
                    Fid::Key => Some(A::KeySave),
                    Fid::CollName => Some(A::CollSave),
                    Fid::ManualName | Fid::ManualArgs => Some(A::ManualSave),
                    Fid::SgdbSearch => Some(A::SgdbSearchGo),
                    Fid::Search => None,
                };
                if let Some(a) = a {
                    self.click(a, crate::gfx::R::default());
                }
                return true;
            }
            0x09 => {
                let next = match f {
                    Fid::ManualName => Some(Fid::ManualArgs),
                    Fid::ManualArgs => Some(Fid::ManualName),
                    _ => None,
                };
                if let Some(nf) = next {
                    if let Some(fl) = self.fields.get_mut(&nf) {
                        fl.anchor = 0;
                        fl.caret = fl.len();
                    }
                    self.focus_field(nf);
                }
                return true;
            }
            _ => return false,
        }
        if changed {
            self.field_changed(f);
        } else if moved {
            self.caret_on = true;
            self.mark_field(f);
        }
        true
    }

    pub fn field_char(&mut self, f: Fid, ch: char) {
        if let Some(fl) = self.fields.get_mut(&f) {
            let mut b = [0u8; 4];
            fl.insert(ch.encode_utf8(&mut b));
        }
        self.field_changed(f);
    }
}
